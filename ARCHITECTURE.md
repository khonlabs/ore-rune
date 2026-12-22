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
│       ├── build.rs        Windows: icon (`Ore.ico`, resource 1) + version ใส่ใน `ore.exe` (winresource)
│       ├── bundle/         `Info.plist` (template ของ release/macos.sh) + `AppIcon.icns` ของ Ore.app; `Ore.ico`
│       │                   (installer ของ Windows คือ `ore.exe` เอง: `rune bundle --format win-setup`);
│       │                   `com.khonlabs.ore.desktop` + `.png` ของ AppImage
│       │                   (release/linux.sh; `StartupWMClass` = app id ที่ `rune::set_app_id` ให้หน้าต่างบน Linux)
│       └── src/
│           ├── main.rs     binary บาง ๆ: เรียก ore_desktop::run()
│           ├── lib.rs      AppSpec (+ `on_open_url` รับ `mailto:` จากระบบ), window chrome, run()
│           ├── app.rs      struct App (state ของหน้าต่าง), Mail (Opening/Open/Failed), scope + selection,
│           │               choose(event), perform(intent), setup/poll/close
│           ├── app/workspace แท็บของหน้าต่างและ pane ในแต่ละแท็บ: ที่ที่ผู้ใช้อยู่ในเมลของแท็บที่แสดง (`Place`), สลับแท็บ
│           │               (`arrive`), เปิด/ปิด pane และสิ่งที่มันถือ, ครึ่งที่คีย์และเมนูพูดถึง (`half`);
│           │               workspace/kept: แท็บที่จำไว้ข้ามการเปิด (`KeptWorkspace`)
│           ├── app/arrivals ฝั่ง app ของ disk thread: สิ่งที่ขอให้เก็บและหา และสิ่งที่มันทำเสร็จ
│           ├── app/compose composer ในหน้าต่าง: อ่านเมลต้นทางของคำตอบบน disk thread (body ไม่อยู่ที่นี่ → ดาวน์โหลด
│           │               จาก server ก่อน: `Originals`), อ่านไฟล์ที่แนบบน worker, เก็บ/ทิ้ง draft, `mailto:`
│           ├── app/outbox  ส่งเมล: hold ไว้ให้ undo, `Mailer` (worker ต่อ account ส่งทีละฉบับตามลำดับ ผ่าน transport และ
│           │               file สำเนาใน Sent ของ server ที่ไม่เก็บเอง), Outbox
│           ├── app/sync    ให้ทุก account ตรงกับ server: `Servers` (session ต่อ account), worker ต่อ account,
│           │               `Syncing` บน UI thread, timer เดียว (`SYNC_DUE`), Get Mail;
│           │               sync/reconnecting: ตื่นจาก sleep หรือ network เปลี่ยน → `Reconnect`;
│           │               sync/providers: `Providers` (session, transport, watch และการเลิกให้สิทธิ์ตามชนิดของ account);
│           │               sync/calendars: ปฏิทินของ account Google และ demo กับ service ของมัน (worker แยกจากเมล);
│           │               sync/downloads: ดาวน์โหลดเมลทั้งฉบับ (body ที่ reader แสดง, เมลที่ composer ตอบ + เมลใหม่ล่วงหน้า);
│           │               sync/nearby: ดึงแถวข้าง ๆ ฉบับที่เปิดล่วงหน้า (เดินไปฉบับถัดไปเปิดทันที);
│           │               sync/watching: watch ต่อ account (server บอกเองว่าอะไรเปลี่ยน → อ่าน scope นั้นทันที);
│           │               sync/older: เมลเก่ากว่าที่นี่จาก server ที่มี ตามที่ list ขอ (Load Older);
│           │               sync/searching: ค้นบน server ของทุก account (worker ค้นต่อ account, ทีละ part ที่ได้);
│           │               sync/threads: conversation ที่เปิด ถาม server ของมันครั้งเดียวว่ามีอะไรอีก (บน worker ค้น);
│           │               sync/leaving: ผู้ใช้กลับมาที่ Ore, หันไปจากมัน และปิดมัน (จังหวะของ watch, ส่งสิ่งที่เปลี่ยนก่อนปิด);
│           │               sync/surveys: ถาม server ว่าเมลทั้งหมดของมันเป็นอย่างไร วันละครั้ง แล้วอ่านฉบับที่ต่างใหม่;
│           │               sync/demo: demo provider (server ใน memory ต่อ demo account + เมลตัวอย่าง,
│           │               service ปฏิทินพร้อม event รอบสัปดาห์นี้)
│           ├── app/accounts แก้ เรียง ลบ account จาก Settings: การลบเก็บกวาดสิ่งที่หน้าต่างถือของ account นั้น
│           │               (เมลและปฏิทินของมันออกจากไฟล์ใน save เดียว แล้ว disk thread ขัดร่องรอยออก)
│           ├── app/keys    รหัสผ่านของ account ในที่เก็บของระบบ: worker ลืมรหัสผ่านของ account ที่ถูกลบตามลำดับ
│           │               (และขอ service เลิกให้สิทธิ์ Ore ด้วย secret ที่อ่านก่อนลืม เมื่อผู้ใช้ขอ); id ที่ยังลืมไม่ได้
│           │               อยู่ในรายการ secret ที่ต้องลืมของ store และถูกกวาดอีกครั้งทุกครั้งที่ Ore เปิด
│           ├── app/signing_in sign in จาก sheet ของ account (Add Account, Password Required, Sign In Required) บน worker ต่อครั้ง:
│           │               ด้วยรหัสกับ server หรือบนหน้าของ service ใน browser (`web`: `OnWeb`, `Browser`), เก็บรหัสหรือ
│           │               refresh token เมื่อถูกรับ แล้วเพิ่ม account หรือให้ account ที่ sign in ใหม่ sync อีกครั้ง
│           ├── app/outside สิ่งที่ Ore ใช้นอกหน้าต่าง (preferences, server, keychain, sign in, เว็บ, logo, folder, แอปโทร,
│           │               accent ที่ผู้ใช้เลือก, provider ของ AI และ key ของมัน): ของผู้ใช้ หรือใน memory (ใช้ accent ของ Ore เอง); client ของ Ore ที่ Google และ Microsoft (`Clients`) จาก
│           │               `ORE_GOOGLE_CLIENT_ID` / `_SECRET` และ `ORE_MICROSOFT_CLIENT_ID`
│           ├── app/mail_app app ที่เปิดลิงก์อีเมล: ถามระบบ (`EmailLinks`) บน worker, ขอเป็น Ore ผ่าน Rune; macos.rs = Launch Services
│           ├── app/links   ลิงก์ที่ผู้ใช้เปิด: อีเมล → composer ของ Ore, โทรศัพท์ → app/phone, ที่เหลือ → Rune (`open_url_then`)
│           ├── app/phone   ลิงก์โทรศัพท์ (`tel:`) ส่งให้แอปโทรของระบบ (`Dialer`) บน worker; โทรไม่ได้ → notice
│           ├── app/accent  accent ที่ผู้ใช้เลือกใน System Settings แทน ember: ถามระบบ (`AccentSetting`) บน worker ตอนเริ่ม
│           │               และทุกครั้งที่ Ore กลับมาหน้าสุด, สีจาก `rune::system_accent()`; macos.rs = defaults
│           ├── app/notify  เมลใหม่ใน notifications ของระบบ (rune-notify) บน worker: post, ปุ่ม, เก็บคืน, ขออนุญาต (`consent`)
│           ├── app/alerts  แจ้งเตือนก่อน event (reminder แบบ pop-up ที่ถึงเวลา) ผ่าน notifications: ดูปฏิทินตามนาฬิกา, Snooze,
│           │               เก็บคืนเมื่อ event หาย, click เปิด event / Join
│           ├── app/updates ทำให้ copy นี้เป็นตัวล่าสุด: `Updating` ถือ `UpdaterService` ของ Rune และฉายสถานะเป็น `Updates`
│           │               ของ settings (แถวใน Settings + progress, ปุ่มท้าย sidebar, เมนู Ore); quit เพื่ออัปเดตผ่าน
│           │               `request_quit_then(QuitReason::Update)`, ใส่ไม่ได้ → notice; `Demo` สำหรับ scene และ test
│           ├── app/assistant ผู้ช่วย AI บน key ของผู้ใช้: `Assistant` (`Setup` + worker `ore-ai` ถามได้ 3 อันพร้อมกัน) ถาม
│           │               model, ขอรายชื่อ model, เก็บ/ลืม key ใน `Vault`; คำตอบกลับไปตาม `Purpose` (สรุปและคำแปลของ
│           │               reader, ผู้ช่วยเขียนของ composer, แชตข้างเมล, Writing Style ของ settings); `Offline` = demo,
│           │               scene และ test ไปไม่ถึง provider
│           │               · assistant/reads.rs (`Reads`: คำถามของแชต และ style ที่กำลังเรียน รอ body ของเมลที่ต้อง
│           │                 อ่าน ทีละ 8 ผ่าน `Bodies` แล้วรอ bytes ของไฟล์ที่ผู้ใช้เพิ่มจาก disk thread: `Files`)
│           │               · assistant/coming.rs (`Coming`: คำตอบที่ worker เขียนมาทีละส่วน + ธง Stop)
│           ├── app/scenes  scene ของ `--snap` (จัด demo ให้แต่ละภาพ); scenes/calendar: ปฏิทิน, scenes/adding: เพิ่ม account, scenes/workspace: แท็บและ pane, scenes/assistant: provider
│           │               ของ demo ใน memory ที่ตอบแบบ Claude
│           ├── app/prefs   preferences ของผู้ใช้ (`rune::prefs`): อ่านครั้งเดียวก่อน frame แรก, เขียนบน worker ของมันเอง
│           ├── app/layout  หน้าต่างจัดไว้อย่างไรตอนปิด (กรอบบน desktop, sidebar; แท็บและ pane อยู่ใน workspace/kept): เปิดครั้งหน้า
│           │               แบบเดิม, กรอบที่ใหญ่กว่าหรือล้นจอถูกจัดให้พอดีจอของมัน
│           ├── app/motion  สิ่งที่ขยับเมื่อไม่มี input ก่อ: list บนจอขยับตามที่มันแสดง (`Shown::moves_to` → `Tx::animated`)
│           ├── app/choosing สิ่งที่เลือกใน list และ reader ที่ตามไป: รัน `selection::step` ที่เดียว แล้ว `Reader::leave` หรือ
│           │               `Reader::open(Arrival)` (เมลมาจากด้านที่ list ถือมันไว้), mark read เมลที่เปิด
│           ├── app/disk    thread เก็บเมลและปฏิทินลง disk: เปิด/โหลดไฟล์, เขียน Changes ตามหลัง, อ่าน body, หาคำใน
│           │               body, ตัด excerpt, เขียนไฟล์แนบออก, อ่านไฟล์แนบให้ผู้ช่วย, จำ logo ของ domain, ปิดตอน quit
│           ├── app/serving worker ต่อ connection (`serve` / `stream`): ทำ job ทีละอัน, ส่งผลกลับ, ปลุกหน้าต่างตอนจบ
│           ├── app/files   ไฟล์แนบที่เปิดและบันทึก: `Transfers` (state machine ต่อการเปิด/บันทึก), เขียนทั้งก้อน,
│           │               ย้ายไปที่ผู้ใช้เลือกบน thread ของมันเอง, ติด mark ของระบบ (quarantine)
│           ├── app/mail    state machine ของ `Mail` (Opening → Open | Unopened → ConfirmingStartOver …);
│           │               `Opening` ถือ `mailto:` ที่มาก่อนเมลเปิด; เปิดเมลไม่ได้ → `Unwritten` บอกผู้ใช้
│           ├── app/bodies  Document + รูปของเมลที่ reader แสดง (ขอ body จาก disk แล้วจาก server, decode รูป,
│           │               fetch รูปจากเว็บ)
│           ├── app/avatars logo ใน face ของผู้ส่ง: `Logos` ของ ore-core, ถามเว็บบน worker (sources: `WebLogos` /
│           │               `DemoLogos`), decode ครั้งเดียว, จำไว้บน disk ผ่าน disk thread
│           ├── app/workers `Workers<J, D>`: งานบน worker ไม่เกิน n อันพร้อมกัน ทิ้งงานที่ยังรอได้ (รูปจากเว็บ, logo,
│           │               invitation, ส่งเมล)
│           ├── app/history History: การเปลี่ยนที่ undo ได้ — เมล, ปฏิทิน, เมลที่ hold ไว้ (ใหม่สุดท้าย, เก็บ 100)
│           │               ระบุด้วย `ChangeId`
│           ├── app/notices Notices: บอกว่าการเปลี่ยนทำอะไร (+ Undo) และอะไรผิดพลาด จับเวลาด้วย rune-kit `ToastStack`
│           ├── app/wake    Wake: ปลุกหน้าต่างจาก thread อื่น
│           ├── app/welcome `App::welcomes` (mail เปิดแล้วแต่ยังไม่มี account) + `Mark`: icon ของ Ore จาก bundle
│           │               decode บน image thread ของ Rune ตอน setup ให้หน้า welcome
│           ├── hosts.rs    impl MessageListHost / OverviewHost / ReaderHost / CalendarHost / OutboxHost / SettingsHost /
│           │               AccountsHost for App (ผู้ช่วย AI ของ reader, composer และ settings ผ่าน `App::assistant`);
│           │               hosts/: workspace (ชื่อ หน้า และของบนแถบของแต่ละ pane จาก feature ที่เป็นเจ้าของ), assistant,
│           │               composer, sidebar
│           ├── shell/      view.rs (SplitView บนพื้นหน้าต่างทึบ `bg_deep`: แถบบนสุด | sidebar | pane ของ
│           │               แท็บที่แสดง และ dock ของ composer ที่มุมทับมัน; Outbox + Restart to Update + ปุ่ม Add Account และ
│           │               Settings ท้าย sidebar; หน้า welcome เมื่อยังไม่มี account; sheet ของ account ทับ Settings). แถบบน: ปุ่ม
│           │               ซ่อน/แสดง sidebar ถัดไฟจราจร ที่เดิมทั้งตอนเปิดและปิด, switch Mail | Calendar, Get Mail (key `get-mail`;
│           │               ขณะอยู่ในปฏิทินเป็น Refresh Calendars), แท็บ, pane ที่เก็บไว้ (pill ละอัน), Add Pane (key `add-pane`),
│           │               ปุ่มผู้ช่วย และ New Message (key `new-message`: ปุ่มทึบ `Submit` หนึ่งเดียวของแถบ) — สองอันท้ายไม่มีเมื่อแท็บ
│           │               มีแต่ปฏิทิน
│           │               · keys.rs (ตารางคีย์ของหน้าต่าง `WINDOW`/`VIEW`/`LIST` แล้วส่งต่อ reader; รวมทุกตารางให้ Settings)
│           │               · keys/latin.rs (คีย์บน layout ที่ไม่ใช่ละติน) · menus.rs (menu bar ของ Mac จากตารางคีย์เดียวกัน)
│           │               · notices.rs (แถบ notice ใต้ content)
│           │               · room.rs (ที่ที่หน้าต่างเหลือให้ sidebar ข้าง pane ของแท็บที่แคบสุดของมัน `Fit::wants`, ข้างผู้ช่วยหน้าคง 480: dock แคบลงได้ถึงความ
│           │               กว้างต่ำสุดของมัน น้อยกว่านั้นพับเก็บ แล้วลอยทับ content เมื่อเรียก (`floating_sidebar`) เพราะปุ่มของ
│           │               rune-kit เปิดแบบ dock เสมอ; sidebar ที่ dock ไว้คงตามที่คนจัด ไว้ใช้ตอนหน้าต่างกว้างอีกและเปิดครั้งหน้า;
│           │               sidebar พับก่อน pane ไหน ๆ จะถูกเก็บ)
│           │               · unopened.rs (หน้าเปิดเมลไม่ได้)
│           └── testing.rs  (test เท่านั้น) Ore ในหน้าต่าง headless: window, settle, click, press, reading …
├── features/               Tier 2: feature crate ละหนึ่งความสามารถ ห้าม depend กันเอง
│   ├── workspace/          ore-feature-workspace: แท็บบนสุดของหน้าต่าง แต่ละแท็บเป็นแถวของ pane ข้างกัน (`Workspace`, `Shows`),
│   │                       แบ่งความกว้าง ลากสลับที่ ย่อเก็บ และเมนู Add Pane; `Fit` (pane ไหนแสดงในหน้าต่างแคบ) — รู้ว่า pane แสดง
│   │                       อะไร ไม่รู้ว่าแสดงอย่างไร (`WorkspaceHost::body`)
│   ├── sidebar/            ore-feature-sidebar: unified scopes (ลากเรียงได้) + mailbox ต่อ account (ปิด/เปิดได้) + badge,
│   │                       เครื่องหมายสถานะ sync ข้างชื่อ account, `Arrangement` (สิ่งที่ผู้ใช้จัด) + footer ที่ app ให้มา,
│   │                       รับเมลที่ลากมาวางบน mailbox (`taking`)
│   ├── message-list/       ore-feature-message-list: หัว list (ชื่อ scope ขนาด display + "2 unread · 9 messages"), virtual rows (cache ต่อ scope หรือการค้นหา + revision;
│   │                       แถวเต็มสามบรรทัด หรือ compact บรรทัดเดียวตาม `Density` ที่ผู้ใช้เลือก: `row_height`), เลือกแถว
│   │                       (คลิก/⌘/⇧, ↑/↓, ⇧↑/⇧↓, ⌘A, Escape), คลิกขวาขอ context menu, ช่องค้นหา (state machine `Search`),
│   │                       excerpt และ face ของแถวบนจอ, แถวท้ายของเมลเก่า (`OlderMail`: ขอเองเมื่อใกล้ท้าย, Try Again),
│   │                       ค้นบน server (`servers`: ถามเมื่อหยุดพิมพ์, หน้าถัดไปเมื่อใกล้ท้าย, แถวท้ายบอกสถานะ),
│   │                       ลากแถวออกจาก list (`carrying`: payload `ore_core::Carried` ให้สิ่งที่รับเมลในหน้าต่าง),
│   │                       list ขยับอย่างไรจากที่แสดงไปที่แสดงต่อ (`motion`: `Shown`)
│   ├── overview/           ore-feature-overview: เมลของ scope ที่เปิดในพริบตาเดียว ใน pane `Page` ตอนยังไม่เลือกเมล — ทักทาย, hero
│   │                       (จำนวน unread ตัวเลขเดียว + กราฟแท่ง 7 วัน + ตัวนับ), การ์ดของคนที่เมลรออยู่, Flagged, Recent files;
│   │                       กดอะไรก็เปิดข้อความของมัน (`OverviewHost::open`); นับจาก `ore_core::glance`
│   ├── reader/             ore-feature-reader: conversation (เปิดขยาย/ยุบทีละข้อความหรือทั้งหมด), เนื้อหาเมล (Document → El; ประวัติที่
│   │                       quote และ signature ตัดไว้หลังจุดสามจุดแบบ Gmail), ขออนุญาตโหลดรูปจากเว็บ,
│   │                       ถามก่อนเปิดลิงก์ที่หลอกตา, ไฟล์แนบ (เปิด, บันทึก, ถามก่อนเปิดไฟล์เสี่ยง), triage (`Command`: Archive/Junk/Trash/Move to…/Delete Forever,
│   │                       Read, Flag — cluster บนแถบของ pane, คีย์เดี่ยว, context menu ของแถว), หลายข้อความ (กองการ์ด + ปุ่มหลัก),
│   │                       เขียนตอบ (Reply / Reply All / Forward, Edit Draft), อ่านแบบ Thread หรือ Chat (bubble ต่อข้อความ,
│   │                       virtual list, `Unfold`), Copy as Markdown และ Print All (state machine `Transcript`), สรุป conversation ด้วย AI
│   │                       (`summary`: state machine `Summary`, การ์ดเหนือ conversation), แปลข้อความแทนที่ในที่เดิม
│   │                       (`translation`: state machine `Translation` ต่อข้อความ, ทั้ง conversation, Show Original;
│   │                       `words`: วาด `ore_ai::Text` ให้การ์ดสรุปและคำแปล)
│   ├── composer/           ore-feature-composer: dock ของ composer (ขยายทีละอัน, ย่อ, เต็มหน้าต่าง, คำตอบใต้ conversation
│   │                       แบบ Gmail: `inline`), field, ไฟล์ที่แนบ,
│   │                       autosave (state machine `Saving`), ปิด/ทิ้ง/ส่ง, ถามก่อนออก (`quitting`), ผู้ช่วยเขียน (`assist`: state machine `Assist`,
│   │                       Write / Rewrite › (รวม Translate To ›), ⌘J), คำแนะนำผู้รับใน To/Cc/Bcc แบบ Gmail
│   │                       (`suggestions`: `Writing::suggesting`, `ComposerHost::people_matching`, PopupList ใต้ field;
│   │                       ↑/↓ เลื่อน, Return/Tab ใส่คนนั้นเป็นชิป, Escape ปิด; ไม่แนะนำคนที่อยู่ใน To/Cc/Bcc แล้ว),
│   │                       ผู้รับเป็นชิปแบบ Gmail (`recipients`: pill ของ Rune ต่อคน),
│   │                       Schedule Send ข้างปุ่ม Send (`scheduling`: เมนูเวลา + dialog Pick Date & Time…,
│   │                       `ComposerHost::schedule`), แถบรูปแบบข้อความแบบ Gmail (`formatting`, `link`)
│   ├── assistant/          ore-feature-assistant: แชตข้างเมล (`Panel`: แชตต่อ conversation หรือชุดเมลที่เลือก, state machine
│   │                       `chat::Phase`), ชิปของเมลที่ model อ่าน, เมลอื่นที่เพิ่มเข้ามา (`adding`: `@` mention ใน field,
│   │                       state machine `Adding`; ชิปแนะนำ; Add to Assistant จากเมนูของแถว), ไฟล์แนบที่เพิ่มให้ model
│   │                       อ่าน (ชิป, `@`, เมนูของไฟล์ใน reader), starter, คำตอบที่อ้างเมลด้วย
│   │                       `[n]`, การ์ด Draft ที่ส่งต่อให้ composer (Reply / Reply All / New Message / Insert), ปุ่ม ✦ บน
│   │                       toolbar และ ⌘J, ประวัติแชต (`history`: เมนูของแชตที่เก็บไว้, `Panel::take_changes` /
│   │                       `restore` ให้ app เก็บลง disk), รับเมลที่ลากมาวางบนแผง (`taking`)
│   ├── outbox/             ore-feature-outbox: ปุ่ม Outbox ใต้ sidebar + popover ของเมลที่ยังไม่ไป, draft ที่ server
│   │                       ไม่ยอมเก็บ และเมลที่ตั้งเวลาส่ง (state machine `Outbox`), Send Again / Try Now / Send Now /
│   │                       Edit / Open / Discard…
│   ├── calendar/           ore-feature-calendar: ปฏิทินใน pane (แท็บ) ของตัวเอง — `Page` (หน้า Day/Week/Month/Year/Schedule/Days:
│   │                       วันของหน้า, ก้าว, ช่วงที่อ่าน = หน้า ±1, ชื่อหัว), `Browsing` (view, วันที่ไป, event ที่เลือก, วันที่
│   │                       list ข้าง ๆ), ช่องค้นใน toolbar + ผลแทนหน้า (`Search`), `CalendarChoices` (วันแรกของสัปดาห์ตาม region ของภาษาระบบหรือที่เลือก,
│   │                       วันหยุดสุดสัปดาห์, จำนวนวันของมุมมองกำหนดเอง, เลขสัปดาห์, สีวันที่มีนัดใน Year, ชั่วโมงทำงาน, zone ที่สอง, คำเชิญที่ปฏิเสธ, ความสูงของชั่วโมง),
│   │                       view ทั้งหก + list ข้างหน้า + sidebar (ช่องค้น, mini month, รายชื่อปฏิทิน, sheet Calendar Settings, sheet Add Calendar),
│   │                       รายละเอียดของ event
│   │                       (`details`), สิ่งที่ทำกับ event ได้ (`actions`), คำถามก่อนเปลี่ยน (`asking`), เมนูของ event
│   │                       (`event_menu`), editor ของ event (`editor`: Custom…, คำแนะนำแขก, Find a Time),
│   │                       ตารางคีย์ (`keys`) และ Go to Date… (`go_to`) — ดูหัวข้อปฏิทินในหน้าต่าง
│   ├── accounts/           ore-feature-accounts: sheet Add Account (Gmail / iCloud Mail / Outlook / Other Mail Server;
│   │                       Gmail มาก่อนและเป็น `Offer::default`), Password Required และ Sign In Required (state machine
│   │                       `Sheet`: ปิด, กรอก, รอ sign in, รอผู้ใช้ใน browser), หน้า welcome ก่อนมี account (mark ของ Ore,
│   │                       ปุ่ม Continue with Gmail, รายการ account ชนิดอื่น; scroll ได้ในหน้าต่างเตี้ย), ปุ่ม Add Account
│   └── settings/           ore-feature-settings: `Choices` (theme, ความหนาแน่นของ list, remote content, logo, undo send, คีย์เดี่ยว), `Updates` + panel (state
│                           machine `Settings`): หน้า General, Accounts (รายการ + หน้าของแต่ละ account), AI (`ai`: provider,
│                           key, model, address ของ server ที่พูด API ของ OpenAI) และ Shortcuts; ปุ่มอัปเดตท้าย sidebar
│                           (`update_button`)
├── crates/                 Tier 3: ชั้นล่างที่ทุก feature ใช้ร่วม
│   ├── ore-ai/             ผู้ช่วย AI แบบ domain ล้วน (ไม่มี UI/IO): `Provider` (OpenAI, Gemini, Claude, server ที่พูด API
│   │                       ของ OpenAI), `Setup` (สิ่งที่ผู้ใช้ตั้ง + `Offer`: Off / Unready / Ready), `Endpoint`, `Task` +
│   │                       `Prompt` (สรุป, แปล, เขียน, เขียนใหม่ ห้าแบบหรือเป็นอีกภาษา), `wire` (`Call` ของแต่ละ provider และอ่านคำตอบ, รายชื่อ
│   │                       model), `Failure` (ประโยคที่บอกผู้ใช้), `Text` (คำตอบเป็นย่อหน้า หัวข้อ และรายการ), `Asking`;
│   │                       แชต: `Source` (conversation, เมลที่เลือก, คน, คำค้น) → `read` → `Reading` (เมลมีเลขกำกับ
│   │                       `Numbers`) → `brief` (เขียนลง `<mail>` ตามงบ), `Question` + `Starter`, `Reply` (`Part::Said` /
│   │                       `Part::Draft`, `cites`), `Listening` (คำตอบแบบ stream ของแต่ละ provider), `style` (Write in My
│   │                       Style: เมลที่ account ส่งเอง `sent`, ตัวอย่าง `samples`, style guide `guide`, address ที่เก็บ
│   │                       `kept_under`), `Language`, `files` (ไฟล์แนบที่ model อ่านได้: `Kind` = ข้อความ หรือ PDF /
│   │                       รูปที่ส่งทั้งไฟล์, `GivenFile` → `ReadFile` → `Enclosure` ในรูปของแต่ละ provider)
│   ├── ore-calendar/       ปฏิทินแบบ domain ล้วน (ไม่มี UI/IO): Calendar (+ `CalendarEdit`: ค่าที่ sheet Calendar
│   │                       Settings แก้และการเปลี่ยนที่มันได้), Event (+ `EventId` ของแถวและ occurrence),
│   │                       EventTime/InstanceStart (เวลา + zone IANA), Rule + Recurrence (RRULE/RDATE/EXDATE/EXRULE),
│   │                       occurrence, search (ค้น event ด้วยคำค้นเดียวกับเมล: กำลังมา + ที่ผ่านไป), notes (notes ของ
│   │                       event เป็น `Text`: HTML เล็ก ๆ ของ Google Calendar หรือข้อความล้วน → บรรทัด style ลิงก์ ผ่านครั้งเดียว),
│   │                       layout (ตารางเวลา, แถบหลายวัน, แถวของเดือน), grid (สัปดาห์/เดือน/หกสัปดาห์/เลขสัปดาห์),
│   │                       busy (เวลาไม่ว่าง, ช่องที่ทุกคนว่าง), alert (reminder ที่ถึงเวลา), permissions, change
│   │                       (`EventChanges`, `CalendarListChange`), describe + repeat (คำบอกกฎแบบ Google), ical
│   │                       (RFC 5545 + VTIMEZONE → zone), invitation (คำเชิญในเมล + REPLY ทางเมล), request (คำขอ
│   │                       ถึง service + state machine ของมัน), intent (การแก้ของผู้ใช้ + scope ของ series), store
│   │                       (`CalendarStore`: สำเนาของ service + คำขอที่ทำทับ, claim/answer, apply/undo, journal),
│   │                       sync (state machine ของการ sync ปฏิทินต่อ account แยกจากของเมล)
│   ├── ore-core/           domain ล้วน (ไม่มี UI/GPU/IO): Account (provider + `Servers` ของ account ที่เก็บเมลบน
│   │                       IMAP), Mailbox, Message, Scope, MailIntent,
│   │                       MailStore (index, threads, apply/undo, search), Selection (state machine ของแถวที่เลือก),
│   │                       Document (เนื้อหาเมลที่แสดงได้อย่างปลอดภัย; `fresh`: สิ่งที่ผู้ส่งเขียนเองไม่รวมประวัติที่ quote
│   │                       และ signature; `markdown`/`plain`: blocks → Markdown หรือ plain text),
│   │                       glance (`Glance::of(store, scope, days)`: scope หนึ่งในพริบตาเดียว — จำนวน, unread ต่อผู้ส่ง
│   │                       (`Writer`), เมลต่อวันของ 7 วัน, ที่ flag ไว้, ที่มีไฟล์ — ให้ overview วาด),
│   │                       chat (conversation เป็นแชท: `ConversationView`, `ChatOrder`, `Side`, `rows` แบ่งวันตาม zone
│   │                       และช่วงของผู้ส่งเดียวกัน, `transcript` เป็น Markdown),
│   │                       density (แถวของ message list แสดงเมลแค่ไหน: `Density` Full สามบรรทัด / Compact บรรทัดเดียว),
│   │                       SearchQuery (+ `Matcher` ที่ใช้กับอะไรก็ได้ที่ `Searchable`, excerpt รอบคำที่ค้นเจอ),
│   │                       compose (Reply/Reply All/Forward → Prefill), Draft,
│   │                       outbox (`Phase` + `step`), later (`SendLater`, `Snooze`: เวลาที่เลือกจากเมนู), OutgoingMessage, remote (ชื่อบน server, scope, cursor,
│   │                       ChangeSet ที่ store apply), change (`Change`: สิ่งที่การเปลี่ยนทำกับ flag และที่ file),
│   │                       request (สิ่งที่ขอ server: `Stage` + `step`, `Call`, `Outcome`), upload (draft ที่กำลังไป
│   │                       server หรือที่ server ไม่ยอมเก็บ: `Upload`, `RefusedDraft`, `DraftSave`, `SaveOutcome`), sync (state machine ของ
│   │                       การ sync ต่อ account: pass, หยุดพัก, `ServerError`), server_search (ค้นบน server:
│   │                       หน้า, hit, frontier, state machine `Search`), thread_search (สิ่งที่ถาม server
│   │                       ถึง conversation ที่เปิด: `ThreadSearch`, `related`), filename (ชื่อไฟล์ที่ปลอดภัย
│   │                       และชื่อบน disk ตาม platform), file_risk (ไฟล์แนบที่ควรถามก่อนเปิด), adding (สิ่งที่กรอก
│   │                       เพื่อเพิ่ม account → `Trial` ที่ลอง sign in หรือ `Problem` ที่ต้องแก้), `Secret` (รหัสผ่านที่
│   │                       ลบจาก memory เมื่อ drop), avatar (domain ของ logo ผู้ส่ง, state machine `Logos`),
│   │                       people (คนที่เคยพบในเมลและบน event → คนที่ข้อความที่พิมพ์อาจหมายถึง), Platform, fixture
│   ├── ore-imap/           IMAP client บน connection ใดก็ได้ (`Read + Write`): อ่าน/parse response, encode command,
│   │                       `Client` (ทีละ command), STARTTLS, sign in, LIST/SELECT/EXAMINE, UID SEARCH/FETCH/STORE/MOVE,
│   │                       APPEND, IDLE, `SearchKey` (ค้นด้วยคำของผู้ใช้เป็น string, `CHARSET UTF-8` เมื่อเกิน ASCII)
│   ├── ore-keychain/       รหัสผ่านของ account ในที่เก็บของระบบ (keychain ของ macOS, Credential Manager, Secret
│   │                       Service) ผ่าน keyring-core: `Keychain` (read/write/delete ของ `Secret`), `Vault` (secret ตามชื่อ
│   │                       ที่ไม่ใช่ของ account: API key ต่อ provider ของ AI)
│   ├── ore-mime/           รูปแบบเมล RFC 5322/MIME (ฟังก์ชันล้วนบน bytes): parser, body layout, HTML/text → Document,
│   │                       HTML → text, builder (`formatted`: ข้อความที่มีรูปแบบ → HTML), mailto:, listing (header ของ list จาก header block + `Outline` +
│   │                       ต้นของ text part ที่ server ให้ ก่อนอ่านทั้งฉบับ) — ใช้โดย app, persistence และ providers ไม่ใช่ feature
│   ├── ore-net/            request ไปเว็บ: HTTPS เท่านั้น (ยกเว้น API บนเครื่องนี้: `http:` ไป loopback, ไม่ผ่าน proxy
│   │                       ไม่ redirect), จำกัดเวลาและขนาด, บอก server ให้น้อยที่สุด (ureq + rustls);
│   │                       `Http`: request ไป API ของ service (method, header, body → status ใดก็ได้ + body;
│   │                       `listen` ส่งคำตอบให้ผู้ฟังทีละส่วนตามที่มา และเลิกเมื่อผู้ฟังบอกพอ);
│   │                       `stream`: connection ไป mail server (TCP, TLS ตั้งแต่ byte แรกหรือหลัง STARTTLS, `HangUp`
│   │                       จาก thread อื่น)
│   ├── ore-page/           หน้าเมล (`Document`) ที่วาดแบบ Ore วาด: กล่อง ตาราง ข้อความ รูป และสิ่งที่ตัดไว้หลัง "…";
│   │                       `Source<H>` บอกว่าเป็นหน้าของอะไร (key, รูป, ลิงก์, ที่ตัด) — reader วาด body ของเมล, composer
│   │                       วาดเมลที่คำตอบแนบไว้ ด้วยตัววาดเดียวกัน
│   ├── ore-oauth/          sign in ด้วย OAuth 2.0 สำหรับ native app: หน้า sign in ใน browser (`Authorization`, `Pkce`),
│   │                       browser กลับมาที่เครื่องนี้ (`Loopback`), แลก token (`exchange` / `refresh` / `revoke`),
│   │                       การ sign in หนึ่งครั้งตั้งแต่ต้นจนได้ refresh token (`SignIn` → `Granted` → `SignedIn`),
│   │                       `AccessTokens` (access token ที่ request ของ account ใช้)
│   ├── ore-smtp/           SMTP client บน connection ใดก็ได้: อ่าน reply, EHLO, STARTTLS, sign in (AUTH PLAIN/LOGIN),
│   │                       ส่งทีละข้อความ (MAIL/RCPT/DATA)
│   ├── ore-store/          เมลและปฏิทินบน disk: SQLite ไฟล์เดียว (bundled), schema + migration, save(Changes) / load /
│   │                       body / write_file / search_bodies / search_text / logo ของ domain / แชตกับผู้ช่วย
│   │                       (chats / save_chats / clear_chats) / save_calendars / load_calendars / clear_calendars /
│   │                       scrub (ร่องรอยของสิ่งที่ลบไม่เหลือในไฟล์); record ที่เป็น JSON เขียนอ่านทีละ field (`json`)
│   ├── ore-sync/           sync กับ server และส่งเมล: `Session` (สิ่งที่ขอ server ทุกชนิด), `Transport` (สิ่งที่ส่งเมล),
│   │                       `run(Job)` บน worker ของ account, `Syncing` (ระหว่าง state machine กับ store),
│   │                       `imap::ImapSession` (session ของ IMAP), `imap::ImapTransport` (ส่งผ่าน SMTP + file สำเนาใน
│   │                       Sent), `imap::GmailImapSession` + `GmailImapTransport` (Gmail ผ่าน IMAP ด้วย app password:
│   │                       label ด้วย X-GM-EXT-1), `smtp` (ต่อ SMTP + sign in + แปลคำตอบ), `sign_in` (ลอง `Trial` ก่อนเก็บอะไร),
│   │                       `Watch` + `WatchHandle` (รอ server บอกเองว่าอะไรเปลี่ยน; `imap::ImapWatch`: IDLE บน Inbox หรือ All
│   │                       Mail ของ Gmail),
│   │                       `demo::DemoServer` (mail server ใน memory + `DemoWatch`), `demo::DemoCalendar` (service
│   │                       ของปฏิทินใน memory), `google` (client ของ Ore ที่
│   │                       Google: endpoint + scope; `Google` = การขอ API ใดของ Google ก็ได้: bearer token, คำปฏิเสธ,
│   │                       quota), `quota` (`Quota`: ส่วนที่ account ใช้ได้ของ quota ของ API ต่อนาที ใช้ร่วมทุก worker
│   │                       ของ account, รอเมื่อเต็ม, ถูกจำกัดอัตรา → ทุก request ของ account รอ; `Timer` = นาฬิกาที่ app ให้),
│   │                       `gmail` (`GmailAccount` → `GmailSession` + `GmailTransport` + `GmailWatch` ผ่าน Gmail
│   │                       API), `calendar` (`CalendarSession`: สิ่งที่ขอ service ของปฏิทินทุกชนิด, `run(Job)` +
│   │                       `Syncing` ของปฏิทิน),
│   │                       `google_calendar` (`GoogleCalendarAccount` → `GoogleCalendarSession` ผ่าน Google Calendar API),
│   │                       `graph` (client ของ Ore ที่ Microsoft: endpoint + scope,
│   │                       `who` = ใครที่ sign in ตาม Microsoft Graph; `GraphAccount` → `GraphSession` +
│   │                       `GraphTransport` + `GraphWatch` ผ่าน Microsoft Graph)
│   ├── ore-ui/             design system บน rune-kit: Theme/Scheme (ink + signal ember, `tints`), 8pt grid, prose,
│   │                       display (ตัวอักษรขนาดใหญ่: hero, title, figure, heading, eyebrow), icons, format, widgets,
│   │                       panes (`Panes`: pane ข้างกันกี่อันก็ได้ ลาก `Seam` (ช่องว่างหรือเส้น) แบ่งความกว้าง ลากที่จับสลับที่), surface (สิ่งที่ของวางอยู่: `pane`,
│   │                       `card`, `raised`, `tile`, `glass`, `cluster`; `PaneStyle` Separate/Joined: pane แยกบนพื้นหน้าต่าง หรือติดกันเป็นผิวเดียว
│   │                       คั่นด้วยเส้น — `Theme::scheme(dark, contrast, panes)` ให้ `Scheme::ground` และ kit ของ shell/แท็บตามแบบนั้น สีเดิมทุกสี), face (`Face`: logo หรือ
│   │                       initials บนสีของคนนั้น, วงแหวนเมื่อมีของรอ, `stack`),
│   │                       keys (`Keys`: คีย์เดี่ยว + chord ของ action หนึ่ง, `Offer`: รายการใน menu bar, `on_mac`,
│   │                       `mac_or`), motion (`step_in`, `stepping`: เนื้อหาที่ก้าวไปหาตัวข้าง ๆ)
│   ├── ore-update/         ทำให้ Ore เป็นตัวล่าสุดด้วย `rune-update`: config ของ Ore (`Copy`, feed `stable/latest.json`,
│   │                       Ed25519 `PUBLIC_KEYS`), `platform` ต่อ OS (Mac: `MacPlatform`, Linux: AppImage,
│   │                       Windows: `windows.rs` = `WindowsPlatform` + installer ของ Rune, รับ install ของ Inno Setup,
│   │                       ลงทะเบียน mailto), `run_if_asked` (`--apply-update`, `--install-windows`, `--uninstall`)
│   └── ore-webview/        เมลที่ออกแบบเป็นหน้า แสดงตามที่ผู้ส่งวาง ใน web view ของระบบผ่าน `wry` (WKWebView, WebView2;
│                           Linux ไม่มี: `SUPPORTED`): `WebPage` (ปิด script ของหน้า, ไม่ออก network, ไม่ navigate,
│                           ไม่เปิด window, ไม่รับ drop), `Page` + `Look` (หน้าที่ `ore_mime::document::original` ทำให้
│                           ปลอดภัย ใต้ style ของ Ore ใน `@layer ore`), origin ของ Ore (`ore-mail:`; หน้าเดียว + รูปตาม
│                           `SourceId` จาก `Pictures` ของ app, CSP เป็น response header), `PageEvent` (ขนาด, ลิงก์, เมนู,
│                           process จบ), `zoom` (ย่อให้พอดี pane ต่ำสุด `LEAST_FIT`)
└── scripts/
    ├── arch-check.sh       guardrails
    ├── release/            release (GitHub Actions `.github/workflows/release.yml` รัน): `macos.sh` (build, sign,
    │                       notarize, DMG + zip), `windows.sh` (installer + zip), `linux.sh` (AppImage x86_64 บน Ubuntu
│                       22.04, appimagetool + runtime pin ด้วย SHA-256), `publish.sh` (หน้า notes + `release.json` + `stable/latest.json` ที่ sign แล้ว
    │                       ใน repo updates), `version.sh`, `setup-secrets.sh` (wizard ตั้ง secret ของ workflow),
    │                       `notices.sh` (third-party notices จาก `Cargo.lock` ด้วย cargo-about: `about.toml` = licence ที่รับ
    │                       + clarification ที่ pin ด้วย SHA-256, `notices.hbs` = template; ไม่ผ่านถ้า licence ไม่อยู่ในรายการ
    │                       หรือ cargo-about เตือน; release build ของทุก push เข้า main รันด้วย)
    ├── windows/            `make-icon.py`: `Ore.ico` จาก `AppIcon.icns`
    └── dmg/                พื้นหลังของหน้าต่าง DMG (`make-background.swift` → `background.tiff`)
```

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

## Mail format (`ore-mime`)

เมลที่เข้ามาเป็นข้อมูลจากใครก็ได้ที่ส่งเมลได้ ทุก reader จึง lenient (อ่านเมลพัง ๆ ในโลกจริงได้) และ **linear ใน
ขนาด input เสมอ** ไม่ว่าจะถูกประดิษฐ์มาอย่างไร (encoded words ที่ไม่ปิด, tag ที่ไม่ปิด, multipart นับแสน part,
grapheme ที่มี combining mark นับแสน) — test ของแต่ละ module มี input แบบนี้ขนาด 1 MB

- **อ่าน:** `ParsedMessage::parse(&bytes)` → `part::parse` (tree ที่ยืม body จาก bytes ไม่ copy; จำกัด
  `MAX_DEPTH` 24 ชั้น, `MAX_PARTS` 1,000 node) → `Layout` ตัดสินจาก `Outline` (tree ที่ไม่มี body) ว่าแสดงอะไรและ
  อะไรเป็นไฟล์ → `content()` คืน `ore_core::Body` + preview + `Attachment` ที่ชื่อไฟล์ถูก sanitize แล้ว
  - `Layout` ใช้ร่วมกันทุก provider: IMAP BODYSTRUCTURE และ Gmail payload สร้าง `Outline` เองได้โดยไม่ต้องมี bytes
  - `HeaderSummary::of_message` อ่านแค่ header block (sync ไม่ต้อง parse ไฟล์แนบ); `traits` คือส่งมาอย่างไร
    (`ore_core::Traits`: `List-Post` → discussion, `List-Id` / `List-Unsubscribe` / `Precedence: bulk|list|junk` → bulk,
    `Auto-Submitted` ที่ไม่ใช่ `no` → automated) ที่ `listed` ใช้เดาหมวดของเมล (ดู แท็บของ Inbox)
  - `listed(reference, received)` → `Header` แบบที่ server list เมลฉบับนั้น (preview และ attachments ตรงกับที่
    `content()` ให้เมื่อดาวน์โหลด); ที่ file, flag และ conversation id เป็นของ server — ผู้เรียกเติมเอง
- **เขียน:** `builder::build(&OutgoingMessage, Purpose, Stamp)` — `Stamp { date, unique }` มาจากผู้เรียก builder
  จึงไม่อ่านนาฬิกาหรือสุ่มเอง (bytes เดิมทุกครั้งสำหรับ stamp เดิม); ทุกค่าที่มาจากเมลขาเข้า (ชื่อ, id, ชื่อไฟล์)
  ผ่าน `single_line`/`addr_spec` ก่อนลง header และทุกบรรทัดไม่เกิน 998 octets
  - ชื่อไฟล์ไปแบบ NFC (macOS แยกสระและวรรณยุกต์ออกจากกัน Windows แสดงมันแยกอย่างนั้น) และไฟล์ข้อความที่เป็น UTF-8 นอก ASCII บอก
    `charset=utf-8` เพราะที่ไม่บอกถูกอ่านเป็น ASCII (RFC 2046 §4.1.2)
  - address ใน header และ envelope ผ่าน `address::mailbox` = `addr_spec` + `ore_core::ascii_domain`: โดเมนนอก ASCII
    เป็น A-label (`ploy@ตัวอย่าง.ไทย` → `ploy@xn--72c1a1bt4awk9o.xn--o3cw4h`) จึงส่งได้แม้ server ไม่มี SMTPUTF8 —
    เหลือแค่ local part นอก ASCII ที่ต้องใช้ SMTPUTF8. `ore-core/src/address/idna.rs` ทำ UTS #46 ToASCII แบบที่ browser ทำ
    (non-transitional, `CheckHyphens` `CheckBidi` `CheckJoiners` `UseSTD3ASCIIRules` `VerifyDnsLength`): map + NFC และ
    status ของ IDNA mapping table จาก `icu_normalizer::uts46`, mark/bidi/joining type จาก `icu_properties`, กฎ joiner
    RFC 5892 Appendix A, bidi rule RFC 5893 §2, A-label ที่พิมพ์มาถูก decode แล้วตรวจแบบเดียวกัน, Punycode RFC 3492
    (`idna/punycode.rs`). โดเมนนอก ASCII ที่ไม่ผ่าน = `is_envelope_path` false → draft ไม่ส่ง (`Unsendable::Unreadable`),
    ไม่เป็นคนใน people; ฝั่งอ่านไม่แปลง `xn--` กลับ (กัน homograph) และ `same_email` ถือว่ารูป U-label กับ A-label
    เป็นที่อยู่เดียวกัน
- **`mailto:`** อ่านได้แค่ to/cc/bcc/subject/body: link มาจากเว็บไหนก็ได้ จึงทำได้แค่เติม composer
- **Document:** `document::of_body(&Body)` อ่าน HTML (หรือ text เมื่อไม่มี HTML) เป็น `ore_core::Document` — ดูหัวข้อถัดไป

## เนื้อหาเมล (Document)

HTML ในเมลมาจากใครก็ได้ จึง **อ่าน ไม่ run**: `Document` บอกได้แค่สิ่งที่แสดงได้อย่างปลอดภัย

- **`ore_core::Document`** — block ของ `Text` ที่มี style และลิงก์: ย่อหน้า, หัวข้อ, pre, quote, list, เส้นคั่น, รูป และสิ่งที่
  หน้าเมลจัดไว้ (เมลจาก service ส่วนใหญ่ออกแบบเป็นหน้า: การ์ดกลางจอ, ตัวเลขเรียงข้างกัน, ตาราง — อ่านเป็นคอลัมน์ข้อความเดียว
  จึงผิดรูป):
  - `Frame` — กล่องที่มี `Look` (`document/look.rs`): พื้น, เส้นขอบ, มุมโค้ง, padding, margin (`Margin::Auto` จัดกลาง), กว้าง/
    max-width (`Length`: px หรือ %), จัดข้อความ, grow; กล่องที่ไม่กำหนดกว้างเต็ม column ของมันจนถึง max-width
  - `Row` — กล่องเรียงข้างกันแบบ flex (grow, justify, cross); `Table` (`document/table.rs`) — grid: span, ความกว้าง column
    (`Table::column_widths` → `ColumnWidth`: `Set` ที่ cell ขอ, `Content` ไม่มี cell ไหนขอแต่มีเนื้อหา, `Empty` ไม่มีทั้งคู่ —
    `Cell::holds`: ช่องว่างและบรรทัดที่มีแต่ space ไม่นับเป็นเนื้อหา), padding/spacing ของ cell, แถวที่ตารางจัดหน้าใช้ก็เป็น grid
    เดียวกัน; `Inline` — รูปและกล่อง inline-block ในบรรทัดเดียว
  - `Space` — ระยะที่หน้ากำหนดระหว่าง block: block ติดกันเว้นแต่มี `Space` คั่น (`Space::PARAGRAPH` = ระยะย่อหน้าของ Ore)
  - `Style` ของข้อความ: หนา, เอียง, ขีดเส้นใต้, ขีดฆ่า, code, สี, พื้น, ขนาด (`TextSize`), line height (`LineHeight`), ลิงก์ที่ไม่
    ขีดเส้น (`unlined`), ตัวพิมพ์ใหญ่หรือเล็ก (`Case`), ระยะระหว่างตัวอักษร (`Tracking`: px หรือส่วนของขนาดตัวอักษร, จำกัด ±64 px /
    ±2 em); ไม่มีฟอนต์ script หรือตำแหน่งอิสระ (position, float) — ทุกอย่างไหลจากบนลงล่างแบบที่ client เมลทำ
  - ย่อหน้าหนึ่งมีบรรทัดขนาดเดียว (ขนาด + line height): Rune ให้ทุกบรรทัดของ text หนึ่งสูงเท่าบรรทัดสูงสุด บรรทัดที่ขนาดต่างจึง
    เป็นย่อหน้าของมันเองที่ติดกัน (ไม่มี `Space`) และ copy ห่างหนึ่งบรรทัด
  - **รูปในบรรทัด** — `Text` มี `TextPicture` (`with_pictures`): รูปที่ยืนระหว่างคำที่ byte offset หนึ่ง (ไอคอนหน้าข้อความ, จุดคั่น
    ระหว่างลิงก์ท้ายเมล); `Image::vertical` คือที่ที่มันอยู่ในบรรทัด (`vertical-align`), `None` = บน baseline. รูปที่ไม่มีคำข้าง ๆ ยังเป็น
    แถว `Inline`. Markdown และ transcript เขียนคำของรูปตรงที่มันยืน
  - **ช่วงที่ไม่ตัดบรรทัด** — `Text::unbroken` (`with_unbroken`): ช่วงที่หน้าให้อยู่บรรทัดเดียว (`white-space: nowrap`) ช่วงละ element
    นอกสุด; สองช่วงที่ติดกันยังตัดบรรทัดตรงรอยต่อได้ แบบ browser ที่รอยต่อเป็นของ element ที่ครอบทั้งสอง. `Text::slice` และการตัด
    ข้อความ (`fresh`) ตัด style, ลิงก์, รูป และช่วงเหล่านี้ไปด้วย
  - **color scheme** (CSS `color-scheme`) — `Document` คือที่หน้าต่างสว่างอ่าน; `color_scheme()` บอกสีที่หน้าออกแบบไว้
    (`ColorScheme::Light`/`Dark`, `None` = ไม่กำหนดสี จึงวาดด้วยสีของ Ore) และหน้าที่อ่านได้ทั้งสองแบบมีที่หน้าต่างมืดอ่าน
    (`with_dark`) — `in_window(window)` คืนที่หน้าต่างนั้นอ่าน; ทั้งสองแบบใช้ตาราง `sources` เดียวกัน (`SourceId` เดียวกัน รูปจึงโหลด
    ครั้งเดียว) และ `Bodies` เก็บ `Document` ทั้งก้อน. Ore ไม่กลับสีหน้าที่ไม่ได้บอกว่าอ่านในที่มืดได้ (การเดาแบบ Gmail/Outlook ทำให้
    logo ปุ่ม และสีของแบรนด์ผิด) — หน้านั้นวาดบนหน้าสว่างตามที่ออกแบบ เหมือน Apple Mail
  - ลิงก์เป็น `Href` (web, mail หรือ phone เท่านั้น — กฎเดียวของสิ่งที่ Ore เปิดได้ ทั้งในเมลและใน event: ที่อยู่ของ video call ก็คือ
    `Conference::video_link` → `Href` ที่เป็น web); `Href::risks` บอกว่าลิงก์หลอกตาไหม (user name หน้า host, IDN,
    IP ตรง ๆ, ข้อความลิงก์เป็น address อื่น) โดยเทียบกับ `Document::link_texts`; `LinkCheck::of(href, shown)` คือลิงก์ที่กดแล้ว
    ต้องถามก่อน (`None` = เปิดได้ทันที) พร้อม `reasons()` เป็นประโยค — reader และรายละเอียดของ event ใช้ตัวเดียวกัน และวาดด้วย
    `ore_ui::widgets::LinkCheckDialog` ตัวเดียวกัน (address เน้น host, เหตุผล, Cancel เป็น default)
  - `document::web_addresses(text)` หา web address ที่เขียนเป็นข้อความ (ไม่รวมเครื่องหมายวรรคตอนท้ายประโยค, linear; จบที่
    เครื่องหมายของจีนและญี่ปุ่นอย่าง `。` `、` `」` และที่เครื่องหมายคำพูดโค้ง ซึ่งเขียนติดกับ address ได้โดยไม่เว้นวรรค) — ที่เดียวที่
    ทั้ง `ore_mime` (เมล) และ `ore_calendar::notes` ใช้
  - **เบอร์โทร** — `Href` รับ `tel:`: ตัดช่องว่างที่แบ่งกลุ่มตัวเลข, ตัวเบอร์เป็นตัวเลขกับ `-.()` หลัง `+` (มีหรือไม่มี) 3–15 หลัก,
    หลัง `,` เป็นปุ่มที่กดต่อ (`0-9 , * #`), parameter หลัง `;`; ไม่มี host จึงไม่มี risk. `document::phone_numbers(text)` หาเบอร์ที่
    เขียนเป็นข้อความแบบระวัง (linear): สากล `+` 7–15 หลัก (trunk `(0)` ไม่นับ), ในประเทศขึ้นต้น `0` ตามด้วยเลขที่ไม่ใช่ 0 รวม 9–12
    หลัก กลุ่มละ ≥ 2 หลัก, อเมริกาเหนือ 3-3-4 (area กับ exchange ขึ้นต้น 2–9, ตัวคั่นเหมือนกันหรือ area ในวงเล็บ); กลุ่มคั่นด้วย
    ช่องว่าง `-` หรือ `.` ตัวเดียว, เบอร์ที่ใช้ `-`/`.` แล้วจบที่ช่องว่าง (PIN ที่ตามมาไม่ติดไปด้วย), ติดตัวอักษร ตัวเลข สกุลเงิน
    หรือ `/ @ # * = & %` ไม่ใช่เบอร์ — วันที่ เวลา meeting ID, PIN, เลขบัญชี เลขบัตร และ version จึงไม่ถูกเดา; `Href::phone(written)`
    ทำเป็นลิงก์ที่โทรตัวเลขของมัน. ใช้กับ notes ของ event (`ore_calendar::notes`: ลิงก์ที่เขียนไว้แล้วชนะเบอร์หรือ address ที่อยู่ใน
    มัน); เมลไม่หาเบอร์ในข้อความ เหมือนเดิม (มีแค่ลิงก์ `tel:` ที่ผู้ส่งเขียน)
  - **เปิด** — `App::open_link`: `Destination::Mail` → composer ของ Ore, `Destination::Phone` → `App::call` → `Phone`
    (`app/phone.rs`, worker "ore-phone"): `Dialer::dial` — `SystemDialer` = crate `open` (`open` ของ macOS, `xdg-open`/`gio` ของ Linux,
    `ShellExecuteW` ของ Windows) เพราะ `Tx::open_url` ของ Rune เปิดแค่ `http:`, `https:` และ `mailto:`; `MemoryDialer` ใน
    `Outside::memory` (demo, scene, test: เบอร์ของ demo เป็นของสมมติ ไม่เคยถึงแอปโทรจริง); ไม่มีแอปไหนโทรได้ → notice
    "Couldn’t call … : no app on this computer makes calls."; web ไปทาง Rune (`open_url_then`) เหมือนเดิม
  - รูปอ้าง `SourceId` ในตาราง `sources` ของ document (source เดียวโหลดครั้งเดียวแม้แสดงหลายที่):
    `Attached` (cid: ของเมลเอง), `Embedded` (data:), `Remote` (https: เสมอ — http ถูกเปลี่ยนเป็น https)
- **`ore_mime::document`** — tree ของ browser + CSS cascade + flow → `Document`:
  - **tree** (`document/tree.rs`) — HTML สร้างเป็น tree ด้วย parsing algorithm ของ HTML standard (html5ever ของ Servo ผ่าน
    `TreeSink` บน arena `Tree`) จึงได้โครงสร้างเดียวกับที่ทุก browser และโปรแกรมเมลได้: element ที่หน้าไม่ปิดจบตรงที่ browser
    จบ, `tbody`/`tr` ที่หน้าละไว้ถูกสร้าง, สิ่งที่เขียนในตารางนอก cell ไปอยู่ก่อนตาราง, emphasis ที่ซ้อนผิดถูกซ่อม, ลิงก์ใน cell
    ของตารางที่ลิงก์ครอบอยู่เป็นลิงก์ของมันเอง ไม่ใช่จุดจบของลิงก์ข้างนอก. `Tree::read` บอก `Reader` (builder ใน `html.rs`)
    ทีละ start / text / end ตามลำดับเอกสาร แบบ iterative; builder ตอบ `Enter::Into` หรือ `Past` (ข้ามทั้ง element: ที่ไม่แสดง,
    ที่ซ่อน, void). แต่ละ element มาพร้อม `Content` (`Words` | `More`) ที่ tree คิดครั้งเดียวหลังสร้าง: มีแต่คำไหม (ข้อความ และ
    element ระดับข้อความของ HTML ที่มีแต่คำ). html5ever ไล่ element ที่ถือเปิดอยู่ทุก tag → อ่านทีละ `READ_AT_ONCE` 1 KB (ตัดก่อน
    `<`) และหยุดอ่านเมื่อถือเกิน `MAX_OPEN` 512 (ขอบความลึกของ Blink, สิบเท่าของเมลดีไซน์) งานจึงตามความยาวหน้าไม่ว่าเขียนมาอย่างไร
  - CSS (`css.rs`, `css/values.rs`): `style` attribute, sheet ใน `<style>` (`css/sheet.rs`) และ presentational attribute (`bgcolor`,
    `align`, `width`, `cellpadding` …) เรียงตามที่ browser ใช้ (specificity, `!important`); ค่าที่สืบทอด (สี, ขนาด, line height,
    จัดข้อความ, ตัวพิมพ์, ระยะตัวอักษร, `white-space`) ไหลลงลูก; ค่า default ของ browser สำหรับ `th`, `small`, `big`, heading, list
    และตาราง (`html/style.rs`). `letter-spacing` เป็น em คิดเป็น px ที่ขนาดของ element เอง ลูกที่ใหญ่กว่าจึงได้ระยะเท่าเดิมแบบ CSS
    (ไม่รู้ขนาดเป็น px เก็บเป็นส่วนของขนาด); `text-transform` วาดได้แค่ `uppercase`/`lowercase` — `capitalize` และแบบอื่นอ่านเป็น
    ตามที่เขียน ไม่ใช่ตัวพิมพ์ของ element ข้างนอก; `white-space` เป็นค่าเดียว `WhiteSpace` (`Normal` | `Unbroken` | `Kept` |
    `KeptWrapping`) ที่บอกทั้งการเก็บช่องว่าง (`keeps`) และการตัดบรรทัด (`wraps`)
  - sheet อ่าน selector แบบ type, class, id, `*`, `:root` ต่อด้วย descendant/child; selector อื่น (sibling, attribute,
    pseudo-class นอกจาก `:link` และ `:root`) ไม่ match อะไร. `@media` (`css/media.rs`) ประเมินแบบ Media Queries 4 (ไม่รู้ = ไม่ใช้)
    ต่อ scheme ที่อ่าน: `prefers-color-scheme` ตอบตาม scheme นั้น, `all`/`screen` จริง, `print` และ media อื่นไม่จริง, feature
    อื่น (ความกว้าง ความละเอียด …) ไม่รู้ — layout ของมือถือจึงไม่ถูกใช้; `@media` ซ้อนได้ `MAX_MEDIA_NESTING` 4 ชั้น
    (ใช้เมื่อทุกชั้นจริง) at-rule อื่นข้ามทั้งก้อน. matching มี
    ขอบเขต: rule ถูกจัดตามสิ่งที่ element ต้องเป็น, ไล่ ancestor ไม่เกิน `MAX_ANCESTORS` 128, ทั้งหน้าไม่เกิน `MATCHING_BUDGET`
    4,000,000 การทดสอบ (เกินแล้ว sheet หยุดใช้ — หน้ายังอ่านได้ด้วย inline style)
  - **readings** (`html.rs`) — scheme ที่หน้าใช้มาจาก `color-scheme` ของ root (`html`/`:root`, ชื่อเก่า `supported-color-schemes`
    ของ WebKit ก็นับ) หรือถ้า root เป็น `normal` ก็ `<meta name="color-scheme">` ตัวแรกที่อ่านได้ (meta ชื่อเก่าเป็นที่สุดท้าย)
    (`css/schemes.rs`): ทั้งสองแบบ → ตามหน้าต่าง, แบบเดียว (`only dark`, `light`) → แบบนั้นเสมอ, ไม่บอก → สว่าง. root อ่าน sheet ที่
    `prefers-color-scheme` ของหน้าต่าง (แบบ browser) แล้วหน้าอ่านด้วย scheme ที่ใช้; หน้าที่สองแบบอ่านเหมือนกันมีแบบเดียว
  - ซ่อน (`Declared::hidden`): `display: none`, `visibility: hidden`, `opacity: 0`, `mso-hide: all` และกล่องสูง 0 ที่ตัดส่วนเกิน (`max-height`/`height` 0 กับ
    `overflow: hidden` — แบบที่เมลใช้สลับรูปของ dark mode) โดยค่าหลังสุดของ cascade ชนะ (rule ใน `@media` เปิดกล่องคืนได้)
  - กล่อง (`html/containers.rs`): element ที่เป็นกล่อง, flex หรือตาราง เป็น `Frame`/`Row`/`Table` — ยกเว้น `blockquote` ที่ style
    วาดแค่เส้นของ quote (ขอบซ้าย, padding ซ้าย, margin ซ้าย: `gmail_quote` ของ Gmail, ของ Yahoo) ซึ่งเป็น `Quote` เปล่า เพราะ Ore
    วาดเส้นข้าง quote เอง (ไม่งั้นมีสองเส้น); quote ที่ออกแบบมากกว่านั้น (พื้น, ขอบด้านอื่น, มุมโค้ง, ความกว้าง) ยังเป็นกล่อง
    (`style::only_quote_line`); ตารางอ่านแถวตาม tree (`RowState`: `Between` | `Open` ที่ถือ `valign` ของแถว) — แถวที่หน้าละไว้
    tree สร้างให้แล้ว (footer ที่เขียนเป็น `</tr><td>` อยู่ใต้การ์ดในแถวของมันเอง ไม่ใช่ column ข้างมัน). inline-block ที่ไม่วาดอะไร
    (`Look::shows` เป็น false) และมีแต่คำ (`Content::Words`) อ่านเป็นคำในบรรทัด ไม่ใช่กล่อง: reader วางกล่องคนละบรรทัดกับคำ กล่อง
    ที่มองไม่เห็นจึงมีแต่จะดึงคำออกจากบรรทัด (ลิงก์ท้ายเมลที่มีจุดคั่น, ชื่อที่หน้ากันไม่ให้ตัดกลางคำ); margin ยุบผ่านกล่องที่ไม่มี
    padding หรือขอบด้านนั้นแบบ CSS, กล่องว่างที่ไม่วาดอะไรไม่เกิดเป็น block; รูปใน `html/pictures.rs`; `flow.rs` ต่อข้อความเป็นย่อหน้า: ย่อหน้าที่มีแต่ nbsp หรือ zero-width (ที่ Outlook ใช้เว้นบรรทัด)
    เป็นบรรทัดว่างสูงเท่าข้อความของมัน, whitespace ล้วนไม่เป็นอะไร, ข้อความขนาด 0 ไม่กินที่
  - รูป inline ยืนในบรรทัดของคำ (`Flow::picture`; ช่องว่างก่อนและหลังมันยังอยู่) และ `Flow::take` ให้ `Written`: `Text` (คำกับรูป
    ที่ยืนระหว่างมัน), `Blank` (บรรทัดว่างที่ถูกถือไว้) หรือ `Pictures` (รูปที่ไม่มีคำข้าง ๆ → แถว `Inline` ที่กล่อง inline-block ข้าง ๆ
    เข้าแถวเดียวกัน); รูปที่ขึ้นบรรทัดอยู่บรรทัดเดียวกับคำที่ตามมา. element ที่ `white-space` ไม่ตัดบรรทัดซึ่งอยู่ใน element ที่ตัด
    เปิดช่วง `unbroken` (`Flow::open_unbroken`/`close_unbroken`, ช่องว่างหน้ามันไม่อยู่ในช่วง แบบลิงก์), ช่วงที่เปิดข้าม `take`
    ไปต่อในย่อหน้าถัดไป
  - linear ในขนาด input, nest ไม่เกิน `MAX_NESTING` 32, รูปไม่เกิน `MAX_IMAGES` 256 source; web address ที่เขียนเป็นข้อความ
    กลายเป็นลิงก์
  - **หน้าที่เขียนกลับเป็น HTML** (`document/original.rs`) — ทางเดียวที่เมลของคนอื่นออกจาก tree เป็น HTML อีกครั้ง: `written(tree,
    target)` เขียนแต่ element, attribute และ style ที่ปลอดภัย และ `Target` ตอบเรื่องที่ต่างกันตามที่ไป (element ไหนอยู่ ลิงก์และรูป
    ชี้ไปไหน style ใช้กับอะไร). มีสองที่ไป: `View` (Original Layout ใน web view) และเมลที่ห่อไปในเมลอื่นหรือในหน้าที่พิมพ์
    (`document/enclosed.rs`: `enclosed(html, scope, files, picture)` → `Enclosed { styles, page }`)
    - เมลที่ห่อไปอยู่ในหน้าของคนอื่น `html` กับ `body` ของมันจึงเป็น `<div>` สองชั้นที่ถือ attribute เดิม (พื้น, `dir`, `lang`, style)
      และทุก selector ใน sheet ของมันถูกจำกัดไว้ใต้ class ของชั้นนอก (`original/scoping.rs`: `html`/`:root` → `.scope`,
      `body` → `.scope > div`) — style ของเมลต้นทางไม่แตะคำที่ผู้ใช้เขียน และของเมลสองฉบับไม่ปนกัน
    - กล่องอยู่ที่ที่มันยืน: `position`, `transform` และ margin ติดลบถูกตัดแบบ Gmail (`styles::moves`) เมลต้นทางจึงเลื่อนมาทับคำที่
      ผู้ใช้เขียนข้างบนไม่ได้. `<style media=…>` ใช้เฉพาะที่ media ของมันจริง (`Tree::sheets` บอก media คู่กับ text ทั้งที่ reader อ่าน
      และที่เขียนกลับ)
    - tree ที่อ่านไม่ครบ (`Tree::is_whole` เป็น false: ซ้อนเกิน `MAX_OPEN`) ไม่ถูกห่อ: ไปเป็น text แทนหน้าที่ขาดครึ่ง
- **หน้าเมล (`crates/ore-page`, ใช้โดย `reader/body.rs` และ `composer/enclosed.rs`)** — `lib.rs` วาด `Document` เป็น selection เดียวทั้งหน้า (copy เป็น plain text
  ย่อหน้าห่างกัน, list copy พร้อม marker; ข้อความทุกชิ้นเลือกได้ผ่าน `ore_ui::widgets::selectable` ด้วย Kit ของหน้าที่มันวาดอยู่ —
  แถบคลุมจึงเห็นบนหน้าขาวของเมลดีไซน์แม้หน้าต่างมืด): `boxes.rs` (กล่องและแถว), `tables.rs` (grid; `Columns`
  บอกว่า column ได้ความกว้างจากไหน), `text.rs`, `lists.rs`, `pictures.rs`. สิ่งที่หน้ากำหนดวาดตามนั้น (สี ขนาดตัวอักษร ความหนา ระยะ ความกว้าง —
  heading ได้ขนาดและระยะบรรทัดของ heading แต่ความหนาตามคำของมัน: heading และ `th` หนาตามค่า default ของ browser ใน cascade
  ซึ่งหน้าเปลี่ยนได้)
  — ขนาดตัวอักษรของหน้าโตตาม `TextScale` ด้วย; สิ่งที่หน้าไม่กำหนดเป็นรูปของ Ore. หน้าวาดตามที่หน้าต่างอ่าน (`body::shown` =
  `Document::in_window` ของ appearance ปัจจุบัน — เปลี่ยน appearance ก็เปลี่ยนทันที ไม่อ่านใหม่) บนหน้าของ scheme ที่มันออกแบบไว้
  (`Scheme::pages`: หน้าสว่างหรือหน้ามืด); หน้าที่ไม่มีสีใช้ Kit ของ theme. ลิงก์ (`links::press`) และ Copy ใช้ที่หน้าต่างนั้นอ่าน
  ส่วน transcript ใช้ที่หน้าต่างสว่างอ่าน (คำเดียวกัน). ระยะและตัวอักษรจาก `ore_ui::prose` ที่ขนาดซึ่งผู้ใช้อ่าน
  (`ReaderHost::text_scale` — preview ที่แสดงแทน body ก็ใหญ่ตาม, ความกว้างของ marker โตตามตัวอักษร); `Case` วาดด้วย
  `El::text_case_ranges` และ `Tracking` ด้วย `SpanStyle::letter_spacing` (px โตตาม `TextScale`, em ตามขนาดที่ run วาด) — สิ่งที่ copy
  อ่านออกเสียง และค้นเจอยังเป็นคำที่หน้าเขียน; ช่วง `unbroken` → `El::no_wrap_ranges` (ไม่แก้ข้อความ ไม่แทนช่องว่างด้วย nbsp);
  ลิงก์สี ink ขีดเส้นใต้จาง ๆ
  (ไม่ใช้ signal); ลิงก์ที่เสี่ยงขึ้น dialog บอกเหตุผล และแสดง address โดยเน้น host แบบ address bar ก่อนเปิด
  (`links.rs`; Cancel เป็นปุ่ม default ที่ Return/Space/Escape ไปถึง, เปิดลิงก์ได้ต้องกด Open Link เท่านั้น); รูปจากเว็บซ่อนไว้จนผู้ใช้กด
  Load Images ทีละข้อความ (ระหว่างนั้นแสดง alt text ในกรอบ ตรงกลาง: ไม่เกินกรอบเหมือน browser ที่เก็บคำของรูปไว้ในกล่องของมัน —
  คำที่กว้างกว่าบรรทัดหรือบรรทัดที่เกินความสูงที่หน้าให้รูปลงท้ายด้วย "…" และ hover เห็นคำทั้งหมด (`help_when_truncated`); ช่องใน
  กรอบครึ่ง step ให้คำได้ที่มากที่สุดในช่องขนาด icon) เว้นแต่เลือกใน Settings ให้โหลดเอง — `RemoteContent::loads_unasked(in_junk)`:
  เมลใน Junk (`MailStore::is_junk`) ไม่โหลดเองเด็ดขาด; `reader::loads_remote_images` เป็นที่เดียวที่ตัดสิน ทั้ง reader และ app ใช้
  - ความกว้าง (`boxes.rs::Sizing`: `Fill` | `Share` | `Content`): กล่องไม่กว้างเกินที่ที่มันอยู่ — ความกว้างเป็น point ของหน้าเป็นความกว้างสูงสุด ไม่ใช่ความกว้างตายตัว;
    `min-width` ของกล่องที่เต็มคอลัมน์แค่ยกความกว้างสูงสุดเมื่อกว้างกว่า (min ชนะ max แบบ CSS) จึงไม่ดันกล่องเลยขอบตอนหน้าต่างแคบ
    (การ์ด `min-width:320px` ของ Google ในเนื้อเมลกว้าง 217 pt); กล่องที่กว้างตามเนื้อหาหรือเป็นสัดส่วนยังใช้ `min-width` เป็นพื้น
    เพราะ Rune ตั้งพื้นที่ "ไม่เกินที่" ไม่ได้
  - ที่ที่หน้าออกแบบ (`Setting::room`): ความกว้างเป็น point ที่หน้าตั้งรอบ block (กล่อง `max-width:600px`, ตาราง `width=600`)
    ไหลลงลูก หักด้วย padding และเส้นขอบ (`boxes::room_inside`) และระยะที่ quote กับ list เยื้อง — `None` ที่ไม่มีอะไรบอก
  - ตาราง (`tables.rs`): ความกว้างที่หน้าตั้งวาดตามนั้น ความกว้างที่หน้าไม่ตั้งเป็นของเนื้อหา แบบ browser — reader ไม่เดาและ
    ไม่วัดเนื้อหาเอง ปล่อยให้ layout engine ซึ่งเป็นคนวางเนื้อหาทำ (เดิมเดาจาก column ที่ตั้ง: ตารางไม่มี width ที่มี gutter 8 pt
    สองข้างกลายเป็นสามส่วนเท่ากัน การ์ดจึงเหลือหนึ่งในสามของ reader และข้อความในนั้นล้นออก)
    - ตัวตาราง ใช้ `Sizing` เดียวกับกล่อง: `width` เป็น point → เต็มที่จนถึงเท่านั้น, เป็น % → ส่วนนั้น, ไม่ตั้ง → กว้างตามเนื้อหา
      (`w_fit`) ภายใน `max-width`/`min-width` แล้ววางตาม margin หรือ alignment ของกล่องรอบมัน. ตารางที่ไม่ตั้ง width ได้ความกว้าง
      จาก column ก่อน (`set_by_columns`): ทุก column เป็น point → ผลรวม + spacing + padding/เส้นขอบ, มี column เป็น % → 100%
    - column (`Columns::of`) จาก `Table::column_widths`: ทุก column ตั้ง → แบ่งตารางตามสัดส่วน; มี column เดียวที่ไม่ตั้ง → ได้ที่
      ที่เหลือ (ตัวที่มีเนื้อหา ไม่มีก็ตัวที่ว่างแบ่งกัน — column ว่างข้าง column ที่มีเนื้อหากว้าง 0); ของความกว้างที่รู้ ทุก column
      เป็น `fr` ตามส่วน จึงย่อพร้อมกันเมื่อ reader แคบ (gutter 72 สองข้างในหน้า 600 เหลือ 456 ให้ข้อความ ไม่ใช่สามส่วนเท่ากัน),
      ของความกว้างที่ไม่รู้ column ที่เป็น point กว้างเท่านั้น (`GridTrack::fixed`) — Rune ไม่มี track "เป็น point แต่ไม่เกินที่"
    - กว้างตามเนื้อหา (`Columns::Content`): ตารางที่กว้างตามเนื้อหา และตารางที่มี column ไม่ตั้งซึ่งมีเนื้อหามากกว่าหนึ่ง ไม่ประกาศ
      track เลย — grid ของ Rune เพิ่ม track แบบ auto ให้ cell ที่วางลงไป: แต่ละ column กว้างเท่าที่เนื้อหาต้องการ, ต้องการมากกว่าที่มีก็
      แบ่งที่กัน ไม่ล้นตาราง; column ที่หน้าตั้งเป็น point cell ของมันถือความกว้างนั้นเอง (`El::w`). Rune ประกาศ track แบบ auto
      ตรง ๆ ไม่ได้ และ track `fr` ทำให้ `w_fit` ไม่ถูกจำกัดด้วยที่ที่มี จึงใช้ track ที่ grid เพิ่มเองทั้งแถว
    - ที่ยังไม่เหมือน browser: เนื้อหาสั้นกว่าตารางในโหมดนี้ (ตารางที่ตั้ง width หรือ `min-width` กว้างกว่าเนื้อหา) grid ยืดทุก
      track เท่ากัน รวม track ของ column ที่เป็น point หรือว่าง — browser แบ่งส่วนเกินให้ column ที่ไม่ตั้งตามเนื้อหาของมัน; และ
      column ที่เป็น % ในโหมดนี้กว้างตามเนื้อหา. column ที่แคบกว่าเนื้อหา (หน้าตั้งไว้แคบเอง) ทำให้ข้อความวาดเลยกล่อง — กดลิงก์
      ตรงส่วนที่เลยไม่ถึง ลากเลือกก็เลยไปถึง cell ข้าง ๆ
  - รูปในบรรทัด (`pictures.rs::Standing`: `In([w, h])` | `Apart` | `Nothing`): รูปที่ยืนในบรรทัดวาดเป็น `El::inline` —
    `InlineBox` ขนาดตายตัวรวม margin ซ้ายขวาและกรอบที่หน้าวาด, `InlineAlign` ตาม `Image::vertical`, กดเป็นลิงก์ได้, select และ copy
    ข้ามมัน; ยังไม่มา ช่องของมันถูกเก็บไว้ถ้ารู้ขนาด, มาไม่ได้ก็เป็นคำของมันบนบรรทัดเดียว, ไม่มีอะไรแสดง (รูปจากเว็บที่ยังไม่โหลด
    ไม่มี alt ไม่รู้สูง) ก็ยังเก็บที่ที่หน้าตั้งไว้ขวางมัน (margin ซ้ายขวาและความกว้าง) ให้คำสองข้างห่างกันแบบ browser — จุดคั่นลิงก์
    ท้ายเมลที่ยังไม่โหลดไม่ทำให้ลิงก์ติดกัน. `InlineBox` กว้างคงที่แต่ reader ไม่รู้
    ความกว้างของตัวเองตอนสร้าง จึงเทียบกับ `Setting::room` หรือ `NARROWEST_LINE` (25 × grid = 200 pt: บรรทัดใน chat bubble ที่ reader
    แคบสุด) — กว้างกว่านั้นหรือกว้างเป็น % เป็น `Apart`: `Page::apart` แยกย่อหน้าเป็นคำก่อน, แถวของรูป, คำหลัง (แบบ browser ที่รูปกว้าง
    กว่าบรรทัดขึ้นบรรทัดของมัน ไม่เกินที่) ก่อน `stacked` วาง block; margin บนล่างของรูปในบรรทัดไม่นับ (`Look` มีแค่ซ้ายขวา)
- **ภาษาที่ไม่เว้นวรรคระหว่างคำ (ไทย, ลาว, เขมร, พม่า)** ตัดบรรทัดระหว่างคำตามพจนานุกรม ไม่ใช่แค่ที่ช่องว่าง: Rune เอาขอบคำจาก ICU
  ของระบบบน macOS (`libicucore`), จากพจนานุกรมตัดบรรทัดของ ICU4X ที่ฝังไว้บน Windows และจากพจนานุกรม ICU4X บน Linux. ใน debug build
  บน macOS จะเห็น `ICU4X data error: No segmentation model for complex script: Thai` ทุกครั้งที่วาดข้อความไทย — มาจากรอบแรกของ ICU4X
  ที่ตั้งใจไม่มีพจนานุกรมก่อน Rune เติมขอบคำจากระบบ, release build ไม่พิมพ์, การตัดบรรทัดถูกต้อง (test
  `thai_written_without_spaces_wraps_between_its_words` ใน `reader/body`); ที่ควรแก้คือ Rune ไม่ส่ง run ของภาษาเหล่านี้ผ่านรอบนั้น
  เมื่อมีพจนานุกรมของระบบ — ไม่ใช่ link พจนานุกรม ICU4X (~3.8 MB) เข้า Ore บน macOS
- **app (`app/bodies`)** — ผ่าน `ReaderHost::{reading, picture}`:
  - body ขอจาก disk thread ตอนข้อความถูกแสดง; ไม่มีบน disk → `App::body_missing` ขอจาก server ของมัน (`app/sync`)
    (`Stage`: Fetching → [Downloading →] Parsing → Read | Unavailable | Failed(`ServerError`)); reader เห็นเป็น `Reading`: Pending
    (ไม่แสดงอะไรช่วงที่ปกติใช้ — ไม่ให้หน้ากระโดดจาก preview เป็น body — แล้วเป็น `Loader` เมื่อนานถึง 0.5 s), Read (Document),
    Unavailable (ไม่มี body และไม่อยู่บน server ที่ Ore ไปถึง หรืออ่านไม่ได้ — แสดง preview แทน), Failed (server ให้ไม่ได้:
    callout เตือนบอกเหตุผล + Try Again เหนือ preview; Try Again = `Bodies::forget` ให้อ่านใหม่ disk ก่อนแล้ว server;
    server ไม่ให้ account เข้าแล้ว (`wants_sign_in`) และ account มี `Reconnection` → ปุ่ม Reconnect… (`reader-reconnect-{id}`,
    `ReaderHost::reconnect` → `accounts::renew`) แทน Try Again เพราะขอซ้ำไม่ช่วย; sign in ใหม่สำเร็จ (`end_sign_in` →
    `App::reconnected`) → `Bodies::forget_failed` ของ account นั้น body จึงมาเองโดยไม่ต้องกดอะไรอีก)
  - body ที่ server ให้ไม่ได้ถูกปล่อยเมื่อไม่ได้แสดง (แม้อยู่ใน 8 ล่าสุด) เปิดอีกครั้งจึงลองใหม่
  - body ไม่เกิน 64 KB แปลงเป็น Document ใน frame ที่มาถึง (~1 ms); ยาวกว่านั้นแปลงบน worker (`rune::task::spawn`)
  - รูป `cid:` มาจาก `InlineImage` ที่มากับ body ซึ่งเก็บไว้คู่กับ Document
  - รูป decode บน image worker ของ Rune (`ImageCache::load_with_limits`, ไม่เกิน 4096 px ต่อด้าน / 16 Mpx);
    แต่ละรูปเป็น state machine `Slot` (Fetching → Decoding → Decoded | Missing)
  - รูปจากเว็บ fetch เฉพาะข้อความที่ผู้ใช้อนุญาต ผ่าน `ore_net::Fetch` ที่ inject ได้ (test ไม่ออกเน็ต) ทีละไม่เกิน
    4 request (`Workers`, `app/workers.rs`); job ที่ยังรอของข้อความที่ปิดไปแล้วถูกทิ้ง
  - เก็บ Document + รูปของข้อความที่แสดงอยู่ และ 8 ข้อความล่าสุด; ที่เหลือปล่อย
  - เมลดีไซน์ end to end (`app/bodies/designed_tests.rs`): หน้าตัวอย่างใน `app/bodies/designed/` (แต่งขึ้นเอง ไม่ใช่เมลของใคร —
    รายงานแบบการ์ด, จดหมายจาก Outlook, newsletter ที่มี dark styles, ใบแจ้งค่าบริการภาษาไทย, แบนเนอร์บนรูปพื้นหลัง, รหัสเข้าระบบบนตารางที่มี
    gutter เป็น point แถวที่ปล่อยให้ browser เริ่มเอง และลิงก์ท้ายเมลตัวพิมพ์ใหญ่เว้นระยะตัวอักษรที่มีจุดคั่นในบรรทัด, แจ้งเตือน
    ความปลอดภัยของบัญชีบนตารางที่หน้าไม่ตั้ง width — กว้างตามเนื้อหาภายใน `max-width` ระหว่าง gutter 8 pt) อ่านผ่าน
    `ore_mime` แล้ววาดโดย reader ในหน้าต่างของ Ore ทั้งสว่างและมืด ที่ขนาดเปิดและแคบสุด; วัดจากที่วาดจริง: ตำแหน่ง, ไม่มีอะไรเลยขอบ
    body, และตำแหน่งกับสีของตัวอักษรจากพิกเซล (`Runtime::capture_subtree_pixels` — กล่องของข้อความกว้างเท่ากล่องเสมอ ไม่ว่าบรรทัดชิดด้านไหน
    และสีของ run ไม่อยู่ใน `ElementInfo`); ลากเลือก, Copy และกดลิงก์ด้วย pointer ตรงที่ตัวอักษรวาดอยู่ และแถบคลุมของสิ่งที่เลือก
    เห็นบนหน้าที่มันอยู่ (พื้นใต้คำเป็นสี selection ของ Kit หน้านั้น). เมลดีไซน์แบบใหม่ที่วาดผิดควรได้หน้าตัวอย่างที่นี่
- **`ore-net`** — `Web` (ureq agent ของรูปกับของ API): HTTPS เท่านั้นรวม redirect (ไม่เกิน 5), cert ตรวจแบบเดียวกับ browser
  ของ OS (platform verifier), ไม่ส่ง cookie หรือ referrer, user agent กลาง ๆ; รูป: timeout 30 s, ไม่เกิน 8 MB; API (`Http`):
  status ใดก็ได้เป็นคำตอบ (body ของ 4xx บอกเหตุผล), ไม่เกิน 96 MB. เวลานับจากที่ไม่มีอะไรขยับ ไม่ใช่จากต้น request: ส่งไม่ออกเลย
  `STUCK` (60 s) หรือเงียบนานกว่าที่สิ่งที่ขอควรใช้ (`Request::quiet`: `QUIET` 45 s ตามปกติ, `TAKING_IN` 2 นาที เมื่อ body ใหญ่กว่า
  `LIGHT` 256 KB หรือ request ที่ทำซ้ำไม่ได้, `THINKING` 5 นาที: model ที่คิดก่อนตอบ) — เมลใหญ่บน connection ช้าจึงไปจนจบ และ
  connection ที่ตายแล้วไม่ถ่วง account ห้านาที. `Http::let_go` ทิ้ง connection ที่เก็บไว้ใช้ซ้ำ (agent ใหม่). ไม่มีคำตอบ
  แยกสองแบบ: `Unreachable` (ยังไม่ได้ถาม: หาชื่อ server ไม่เจอ, ต่อไม่ติด, cert ไม่ผ่าน) / `Unanswered` (connection ขาดหรือช้า
  เกินหลังต่อแล้ว: server อาจได้ request ไปทั้งก้อน — เมลที่ส่งอาจไปแล้ว). แยกด้วย *เมื่อไหร่* ที่ล้ม ไม่ใช่ด้วยชนิดของ error
  (`reaching.rs`): resolver และ connector ของ agent ติดเครื่องหมาย `NotReached` ให้ทุกอย่างที่ล้มก่อน request ออก

## Conversation (`reader/conversation`, `reader/card`)

reader แสดงทั้ง conversation ของเมลที่เปิด เก่าสุดก่อน (`MailStore::conversation`: ไม่รวมเมลใน Trash/Junk ยกเว้นตัวที่เปิด
และแต่ละข้อความครั้งเดียว ด้วยสำเนาที่แสดงมัน — ดูสำเนาของข้อความเดียวกันในหัวข้อ list) ยกเว้น draft ที่กำลังเขียนอยู่ใน
composer (`conversation::messages`, `ReaderHost::written_in` → `WrittenIn::{Reader, Elsewhere}`): autosave file มันเป็นเมลใน
conversation เดียวกัน จึงแสดงที่ composer ที่เดียว ไม่ซ้ำเป็นการ์ด — เว้นแต่มันคือเมลที่เปิดอยู่และเขียนที่มุม. composer ที่รอ
conversation ของมันอยู่โดยไม่มีใครเห็น (เช่นข้อความที่ตอบไปอยู่ใน Trash) ไม่นับว่าเขียนอยู่ที่ไหน: draft แสดงเป็นการ์ดตามปกติ

- **`Fold`** — แต่ละข้อความเป็น `Open` (ตัวที่เปิด: เต็มเสมอ ไม่มีอะไรยุบมัน) | `OpenedUp` | `Closed` (บรรทัดเดียว:
  ผู้ส่ง วันที่ ต้นข้อความ จุด unread และคลิปเมื่อมีไฟล์); `Reader::fold` ตัดสินจาก `opened: HashMap<MessageId, bool>` (สิ่งที่
  คนเลือกเอง) ไม่งั้นตาม unread; `reader::shown` (ข้อความที่ไม่ `Closed`) คือ body ที่ app ไปอ่านมา
- **เปิด/ยุบ** — กด header ของข้อความ (pointer) หรือ chevron ของมัน (`IconButton` ที่ keyboard และ assistive technology ถึง,
  มี `expanded`; ลูกศรหมุนกลับหัวแทนการเปลี่ยนไอคอน); Expand All / Collapse All ใน More (⋯) ของ toolbar และคีย์ `;` / `:` แบบ Gmail
  (`reader::on_key` → `expand_all`, false เมื่อไม่มีอะไรเปลี่ยน)
- **หน้า** — `conversation::page(key, header, said)`: หัวเรื่องขนาด `display::title` (เยื้อง `HEADER_INSET` = 24 pt ตรงกับ
  face ในการ์ดข้างล่าง) และเมื่อมีมากกว่าหนึ่งฉบับ บรรทัดเล็กใต้มัน — face ของทุกคนใน conversation คนละครั้ง ซ้อนกันเป็นกลุ่ม
  (`reader-people`, `face::stack` ไม่เกิน 4) ก่อนจำนวนข้อความ; header ไม่มีปุ่ม สิ่งที่ทำกับ conversation อยู่บน toolbar
  (`reader/toolbar`) ทั้งหมด; การ์ดของข้อความที่เปิดเต็มมีแค่ Reply (หรือ Edit Draft) กับ More (⋮) ที่เหลือ (Reply All,
  Forward, Summarize Message, Translate) อยู่ใต้ More แบบ Gmail; แต่ละข้อความเป็นการ์ดของตัวเองใน pane (`surface::card` ตัวที่เปิด, `surface::tile`
  ตัวที่ยุบ; ห่างขอบ pane 8 pt, เนื้อหาในการ์ดเยื้อง 16 pt); หน้าจบสูงกว่าการ์ด
  สุดท้าย `BAR_ROOM` ให้แถบตอบที่ลอยอยู่ไม่บังท้าย conversation. แชตใช้หน้าเดียวกัน bubble เยื้องเท่าหัวเรื่อง
- **แถบตอบ (`answer::foot`)** — กระจก (`surface::glass`, key `reader-bar`) ลอยกลางท้าย pane (`reader-bar-row` อยู่ตลอด แถบจางเข้า
  และจางออกในนั้น): face กับชื่อของคนที่ reply จะไปหาจริง + "Reply to {ชื่อ}…" (`compose::replies_to` กติกาเดียวกับ Reply:
  เมลของตัวเองจึงบอกชื่อผู้รับ ไม่ใช่ตัวเอง; ไม่มีใคร → "Reply…"; `reader-reply-to`: กดทั้งแถบ = เริ่ม reply) แล้ว Forward · Reply All ·
  Reply (`reader-{key}`, ตัวสุดท้ายเป็นหมึก `Contrast` ตรงที่มือไปถึง, tooltip บอกคีย์); draft → "Go on with this draft…"; หลบเมื่อ
  มีคำตอบเขียนอยู่ใต้ conversation หรือ composer ที่มุมทับท้าย pane เดียวกัน (`ReaderHost::covers_foot`) — ปุ่มบนการ์ดและคีย์ยัง
  ตอบได้. แถบของ pane ไม่มีปุ่มตอบ
- **คำตอบใต้ conversation (`ReaderHost::answer_here`)** — reader ถาม app ว่ามีอะไรเขียนอยู่ใต้ conversation ที่เปิดไหม (app ส่ง
  `composer::inline`); มีก็วางต่อจากข้อความสุดท้ายแทนแถบตอบ. viewport ของหน้ามี `scroll_margin(BAR_ROOM)` ให้สิ่งที่มันพาเข้ามา
  เห็น (การ์ดคำตอบตอนเปิด) หยุดเหนือสิ่งที่ลอยทับท้ายหน้า
- **header** — face (`ore_ui::face::Face`: logo ของบริษัทที่ผู้ส่งเขียนมา (ดู Avatars) ไม่งั้น initials — `Address::initials`:
  อักษรแรกของคำแรกกับคำสุดท้ายของชื่อ หรือของ address ก่อน `@`/`+`, ข้ามสระหน้าของไทย/ลาว — บนสีของคนนั้นเอง
  (`Scheme::tint_of(email)`: คนเดิมสีเดิมทุกที่ จึงจำผู้ส่งได้ก่อนอ่านชื่อ), ชื่อ, `<address>`, วันที่, แล้ว
  To / Cc / Bcc (รู้เฉพาะเมลที่ส่งจากที่นี่) / Reply-To (เมื่อไม่ใช่ผู้ส่ง) ครบทุก address และเลือก copy ได้
- **เริ่มใหม่ทุกครั้ง** — เมื่อเมลที่เปิดเปลี่ยน app เรียก `Reader::open(arrival)` (หรือ `Reader::leave` เมื่อไม่เหลือเมลเปิด):
  จบคำถามที่ค้าง ลืมการเปิด/ยุบ (consent รูปจากเว็บยังอยู่); scroll viewport ใช้ key ตามเมลที่เปิด (`reader-{id}`)
  เมลใหม่จึงเป็นหน้าใหม่ที่เริ่มบนสุดเสมอ
- **มาจากด้านที่ list ถือไว้** — `Arrival::between(shown, next, rows)`: เมลที่อยู่ต่ำกว่าเมลที่ reader แสดงก่อนใน list
  (`FromBelow`) ขึ้นมาจากข้างล่างหนึ่งก้าว (`motion::STEP` = `space::XL`) พร้อมจางเข้า, ที่อยู่สูงกว่า (`FromAbove`) ลงมาจาก
  ข้างบน, นอกนั้น (`InPlace`: ไม่มีเมลก่อน, เมลก่อนถูกย้ายออกไปแล้ว เช่น archive) แสดงที่ของมันทันที; หน้าเก่าหายทันทีไม่จาง
  ทับ (`motion::stepping`: `child_exit(Transition::none())` + clip ให้หน้าขยับในกรอบของ reader ไม่ทับแถบของ pane); ปุ่มของ
  reader อยู่บนแถบนั้นจึงอยู่นิ่ง; Reduce Motion ให้ Rune เล่นแค่การจาง. `App::arrive` เรียก `Reader::rest` — หน้าที่
  mount ใหม่เพราะแท็บของมันกลับมาแสดง (Rune เล่น entrance ของลูกที่ mount พร้อมพ่อด้วย) ไม่ขึ้นมาจากข้างล่างซ้ำ
- **เนื้อหาที่ตัด (trimmed content)** — แบบ Gmail: body ของแต่ละข้อความ (`body::view`) แสดงสิ่งที่ผู้ส่งเขียนเอง (`fresh`, ดู Chat)
  แล้ว `widgets::ellipsis_toggle` (key `reader-trimmed-{id}`) อยู่ตรงที่ตัดประวัติที่ quote และ signature ออก; กดแล้วสิ่งที่ตัดขึ้นใต้ pill
  (`reader-trimmed-{id}-content`, `ore-page/src/trimmed.rs`) ตามลำดับในเอกสาร กดอีกครั้งซ่อน. คำลงท้ายใต้ quote อยู่ใต้ทั้งสองตามที่ผู้ส่งเขียน
  ของเหนือ pill จึงไม่ขยับ; เมลที่ไม่มีอะไรตัดแสดงทั้งฉบับไม่มี pill. `Reader::untrimmed` จำต่อข้อความ ใช้ร่วม Thread กับ Chat
  ลืมเมื่อออกจาก conversation (`Reader::open`); Expand All ไม่แตะ. scene `reading-trimmed` / `reading-chat-trimmed`
- **เมลหาย** — เมลที่เปิดหายจาก store ระหว่างเปิด (เช่นถูกลบจากเครื่องอื่น) แสดง "Message unavailable" และ toolbar ว่าง

## Chat (`ore_core::chat`, `ore_core::document::fresh`, `reader/chat`, `reader/bubble`, `reader/transcript`)

อ่าน conversation ได้สองแบบ (`ConversationView`): **Thread** (ทุกข้อความเต็ม ตามหัวข้อด้านบน — ค่าเริ่มต้น) หรือ **Chat**
(bubble ของสิ่งที่แต่ละข้อความพูดเอง) สลับได้ด้วยปุ่มคู่บน toolbar (`reader-view-thread` / `reader-view-chat`, icon `THREAD` /
`CHAT`, อันที่ใช้อยู่ `pressed`) หรือ Read as Thread / Read as Chat ใน More เมื่อปุ่มถูกพับ; ที่เลือกคือ `Choices::conversation_view` (Settings → General → Reading → Default conversation
view ก็ตัวเดียวกัน) host เก็บผ่าน `make_choice` ใน prefs (`reading.conversation-view` = `"thread"`/`"chat"`) จึงเป็นของทุก
conversation ต่อจากนั้นและหลังเปิด Ore ใหม่

- **`fresh(document)`** (core) — สิ่งที่ผู้ส่งเขียนเอง: ตัดประวัติ = quote ที่ปิดท้ายพร้อมบรรทัดนำ ("On … wrote:", บรรทัด
  สั้นที่ลงท้าย `:`/`：` ภาษาใดก็ได้, "On …" ที่ Gmail หักสองบรรทัด) หรือ header ของ Outlook ("From:" ที่มี "Sent:"/"Date:"
  ตามมา, "-----Original Message-----", "Forwarded message") พร้อมเส้นเหนือมัน; คำลงท้ายสั้น ๆ ใต้ quote ("พลอย",
  "Thanks,\nNok": ≤ 2 บรรทัด, บรรทัดละ ≤ 40 ตัว ≤ 4 คำ, ไม่จบด้วยประโยคหรือคำถาม) อยู่ต่อ ถ้า quote ที่ปิดท้ายเป็น quote
  เดียวของเมล; quote ที่อยู่ระหว่างคำตอบอยู่ครบ (คือสิ่งที่แต่ละคำตอบตอบ); signature = หลังบรรทัด `--` สุดท้าย หรือย่อหน้า
  "Sent from my …"/"Get Outlook for …". กล่องที่หน้าเมลวาดครอบไม่บังประวัติ: กล่องที่มีแต่ quote นับเป็น quote (quote ที่หน้า
  ออกแบบเอง เช่นมีพื้น อ่านได้เป็น `Frame` ครอบ `Quote`; เส้นข้าง quote ของ Gmail เป็น `Quote` เปล่าตั้งแต่ใน `ore-mime`) และ
  กล่องที่ขึ้นต้นด้วย header เริ่มประวัติที่กล่องนั้น (Outlook วาดเส้นเหนือ header ด้วยขอบบนของกล่อง). ไม่มีวันเหลือว่าง:
  เมลที่เป็นประวัติล้วน (forward เปล่า) แสดงทั้งฉบับ; linear เสมอ.
  สิ่งที่ตัดไม่หาย: `before()` (ที่พูดเหนือส่วนที่ตัด) → `left_out()` (ประวัติและ signature ตามลำดับในเอกสาร เริ่มที่บรรทัดแรกที่มีอะไร;
  ย่อหน้าที่ถูกตัดกลางแบ่งด้วย `Text::before`/`Text::after` พร้อม style และลิงก์) → `after()` (คำลงท้าย); `blocks()` = before + after
- **`rows(store, conversation, zone, order)`** (core) — เรียงตาม `(received, id)` (คงที่เมื่อเวลาเท่ากัน), `NewestFirst`
  (ค่าเริ่มต้น เหมือน list) กลับทั้งแชท; `Row::Day` ทุกครั้งที่วันใน zone ของคนเปลี่ยน (วันตามปฏิทิน ข้าม DST ถูก);
  `Side::of`: `Outgoing` เมื่อ address ใด ๆ ของ account ใดก็ได้ของคน `owns` ผู้ส่ง (draft ด้วย); `leads` = ต้นวัน, คนส่ง
  เปลี่ยน, หรือห่างเกิน `RUN_GAP` (10 นาที) — bubble ที่ leads มีชื่อ (และ face ฝั่งขาเข้า)
- **reader** — `chat::view`: scroll ที่ key ตามเมลที่เปิด (`reader-chat-{id}`) ถือหัว + `virtual_rows` (`reader-chat`, role
  feed) ที่สร้างเฉพาะแถวบนจอ; แถว `Day` เป็น pill กลางจอที่ติดบนสุดขณะ scroll (`virtual_sticky_headers`); bubble ของเมลที่
  เปิดถูก select และ reveal; `rows` cache ใน `Selector` ตาม (เมลที่เปิด, `store.revision`, order, zone).
  `reader::shown` ใน Chat = แถวบนจอ ±`NEAR` (12) จาก `on_visible_rows` (ก่อน layout แรก: รอบเมลที่เปิด) — conversation
  ร้อยกว่าฉบับจึงอ่าน body แค่ที่ใกล้จอ
- **bubble** (`bubble.rs`) — ขาเข้าซ้าย (กรอบ `border_muted`), ของคนเองขวา (พื้น `layer_01`), ฝั่งตรงข้ามเว้น
  `GUTTER`; สถานะ `Unfold`: brief (ไม่มีค่าใน map) → `fresh` และเมื่อยาวเกิน `BRIEF` (1,200 ตัว) แสดง block แรก ๆ + Show
  More (`More`) | `Whole` (To/Cc, ปุ่มตอบ) — กดชื่อผู้ส่ง, chevron (Show Details) หรือ Return; เมื่อที่พูดแสดงครบ (`More`/`Whole`
  หรือสั้นพอ) จุดสามจุดอยู่ตรงที่ตัดแบบเดียวกับ Thread (ดู Conversation); ↑/↓ ย้าย
  focus ไป bubble ข้าง ๆ (`tx.focus` + `scroll_into_view`); footer: เวลา, จุด unread, ธง; ไฟล์เป็น chip; ไม่มีข้อความและไม่มี
  ไฟล์ → "No text"; body ยังมา/อ่านไม่ได้/ล้ม ใช้ loader/preview/callout เดียวกับ thread. secondary press เปิดเมนูเดียวกับแถว
  ของ list บนข้อความนั้น (`MessagesMenu { on: Opened::Bubble }`: Reply/Reply All/Forward, Archive/Junk/Trash/Move to,
  Read/Flag) ปิดท้ายด้วย Copy (`plain(fresh)`); "Star" ของ spec คือ Flag. เมนูของข้อความเดียว (bubble และ ⋮) ทำกับข้อความนั้น
  ข้อความเดียว ไม่ใช่ทั้ง conversation (`Opened::extent` → `Extent::Messages`) เว้นแต่ Mute ซึ่งเป็นของ conversation
- **ปุ่ม More (⋮) ของแต่ละข้อความ** (`menu::more_button`, key `reader-message-{id}-more`) แบบ Gmail — เมนูเดียวกับแถว
  (`MessagesMenu { on: Opened::More, at: None }`, anchor ใต้ปุ่ม) ปิดท้ายด้วย Summarize/Translate, Print (ฉบับเดียว) และ
  Download Message. ทุกเมนูของข้อความมี Forward as Attachment (หลายฉบับได้)
- **ข้อความเป็นไฟล์** (`app/sources.rs`, state machine `Sources`) — Download Message: Save dialog (`<หัวเรื่อง>.eml`, เริ่มที่
  Downloads) → ขอ source จาก server → `files::Event::Put` เขียนทั้งก้อนบน thread ของมันเอง; Forward as Attachment: ขอ
  source ทุกฉบับ → `composer::open_with_files` เปิดข้อความใหม่ (ฉบับเดียวใช้ `Fwd: หัวเรื่อง`, account ของฉบับแรก) ที่แนบ
  แต่ละฉบับเป็น `message/rfc822` ชื่อไม่ซ้ำกัน (`file_name`); source เดียวกันที่หลายคำขอรอ มาครั้งเดียวให้ทุกคำขอ; ฉบับที่
  ไม่มีบน server หรือ server ให้ไม่ได้ บอกผู้ใช้ทีละฉบับ ที่เหลือยังส่งต่อได้
- **Copy as Markdown / Print All** (`transcript.rs`) — state machine `Transcript { Idle, Gathering { open, wanted } }`
  (`Wanted::{Copy, Print}`) + `step(Event) -> Effect`:
  กดแล้ว `reader::shown` คืนทั้ง conversation ให้ app อ่านทุก body; `reader::poll_transcript` (ใน `App::poll` หลัง
  `refresh_bodies`) copy เมื่อไม่มี body ไหน `Pending` (อ่านไม่ได้ → ใช้ preview), ทิ้งเมื่อเมลที่เปิดเปลี่ยน; อยู่ใน More (⋯)
  ของ toolbar (`reader-copy-markdown`, `reader-print`) ซึ่งเป็น loader ระหว่างรอ. `transcript()` (core): `# หัวเรื่องของฉบับแรก`, แต่ละฉบับเก่าสุดก่อน `**ชื่อ** · วันเวลา`, `markdown(fresh)`,
  `*Attached: …*`, คั่นด้วย `---`; `markdown` เขียน inline style/link ให้ถูก (marker ไม่ครอบช่องว่าง, fence ยาวกว่า backtick
  ใน code, `<href>`), ตาราง pipe, รูปเป็น `[Image: alt]` ไม่ใส่ URL
  - Print All แบบ Gmail (`reader-print` ใน More ของ toolbar, ⌘P, File › Print All…): เมื่อ body ครบ
    `ReaderHost::print(conversation)` → `App::print` ทำ `ore_mime::printout::Printout` (หัวเรื่อง, account, ต่อฉบับ: ผู้ส่ง,
    วันเวลา, To/Cc, preview, โหลดรูปจากเว็บไหม) → transfer แบบเปิด: disk อ่าน body จริงของทุกฉบับ, `printout::page`
    เขียนหน้า HTML ลง `Opened/print-<id>/<หัวเรื่อง>.html` แล้วให้ระบบเปิดใน browser ซึ่งสั่งพิมพ์เอง. หน้านี้คือเมลจากใครก็ได้
    ที่เปิดนอก Ore จึงป้องกันตัวเองด้วย CSP: script เดียวที่ run คือที่สั่งพิมพ์ (nonce สุ่มต่อครั้ง), ไม่โหลดอะไรจากเว็บ
    ยกเว้นรูปเมื่อผู้ใช้โหลดรูปของทุกฉบับ, ไม่มี form/`<base>`; แต่ละฉบับผ่าน `document::enclosed` (scope `ore-page-{index}`)
    style ของฉบับหนึ่งจึงไม่ถึงอีกฉบับหรือหัวของหน้า, รูปในเมล (`cid:`) ใส่เป็น `data:` เฉพาะชนิดรูป; body ที่ไม่มีใช้ preview
- **แปลภาษา** — ผ่านผู้ช่วย AI บน key ของผู้ใช้ (ดู "ผู้ช่วย AI › แปล"); ไม่มีการแปลอัตโนมัติ: ทุกครั้งคือผู้ใช้กดเอง

## Avatars (`ore_core::avatar`, `store/logos.rs`, `app/avatars`)

face ของผู้ส่ง (แถวใน list, header ของแต่ละข้อความใน conversation, การ์ดบนสุดของกองที่เลือกหลายฉบับ) เป็น initials เว้นแต่
domain ที่เขาเขียนมามี logo ที่ Ore แสดงได้

- **domain ของ logo** — `avatar::logo_domain`: สองป้ายท้ายของ host หรือสามป้ายใต้ second level ของประเทศ (`co.th`, `ac.uk`)
  โดยไม่ใช้ public suffix list: `notifications@mail.github.com` → `github.com`; ไม่มีสำหรับ mailbox provider ที่ใครก็มี
  address ได้ (gmail.com, icloud.com, outlook.com …, relay ที่ซ่อน address จริง) และสิ่งที่ไม่ใช่ domain ธรรมดา;
  `MailStore::logo_domain` ตัด domain ของ account และ alias ของผู้ใช้เองออกด้วย — logo ขององค์กรตัวเองไม่ได้บอกว่าใครเขียน
- **`Logos`** — state machine ต่อ domain: `Recalling` (อ่านสิ่งที่ run ก่อนรู้จาก disk) → `Fetching { stale }` (ถามเว็บ,
  แสดง logo เก่าระหว่างนั้น) → `Known(bytes)` | `Lacking` | `Unreached { at }`; `step(&mut Logos, Event, now) -> Vec<Effect>`:
  `Wanted` / `Recalled { kept }` / `Fetched { answer }` / `Forget` → `Recall` / `Fetch` / `Keep { kept }` / `Clear`
  - ถามเว็บเมื่อ disk ไม่มีอะไร, เมื่อ logo ที่เก็บอายุครบ `LOGO_MAX_AGE` (30 วัน เผื่อบริษัทเปลี่ยน logo), domain ที่ไม่มี
    logo ครบ `LACKING_MAX_AGE` (7 วัน), ถามไม่ถึงครบ `UNREACHED_RETRY` (10 นาที, เมื่อ face ยังแสดงอยู่)
  - `Lacking` ขณะมี logo เก่า → เก็บ logo เก่าต่ออีกรอบ (คำตอบแย่ครั้งเดียวไม่ทำให้เสีย logo ที่เคยใช้ได้); `Unreached`
    ไม่เก็บอะไร (ไม่ได้รู้อะไรเพิ่ม: run ถัดไปถามใหม่)
- **บน disk** — ตาราง `logo` (V11) ในไฟล์เมล: domain → รูปตามที่เว็บให้ (NULL = ไม่มีที่ใช้ได้) + `checked`; ไม่ใช่เมลจึงไม่ผ่าน
  `Changes`: `Disk::recall_logo` / `keep_logo` / `clear_logos` เป็น job ใน queue เดียวกับงานอื่นของ disk thread (ล้างแล้วถาม
  คืนจึงไม่เจอของเก่า, ลบ account แล้ว quit ทันทีก็ยังล้าง); อ่านไม่ได้ = ถามเว็บ, เขียนไม่ได้ = run ถัดไปถามใหม่ — ไม่บอกผู้ใช้
- **ที่มา (`app/avatars/sources.rs`)** — `LogoSource::logo(domain) -> Answer` (block จึงเรียกบน worker); `Outside` เลือก:
  - `WebLogos`: favicon service ของ Google (`https://www.google.com/s2/favicons?domain=…&sz=128`) ผ่าน `ore_net::Fetch` — ฟรี
    ไม่ต้องมี key และรู้แค่ domain ไม่เคยรู้ address ของใคร; ถามไม่ถึง, 429, 5xx → `Unreached`; status อื่น, ใหญ่เกิน, ไม่ใช่
    HTTPS → `Lacking`
  - `DemoLogos` (เมลใน memory: `--demo`, scene, test): mark SVG ของบริษัทใน demo, domain อื่น `Lacking` — ไม่ออกเน็ต
- **`Avatars` (`app/avatars.rs`)** — ทุก `poll` `App::refresh_faces` รวม email ของ face ที่อยู่บนจอ (`message_list::faces`:
  ผู้ส่งของแถวในช่วงที่มองเห็น; `reader::faces`: ทั้ง conversation หรือการ์ดบนสุดของกอง) → `logo_domain` → `Wanted`:
  domain ที่ไม่เคยแสดง face ไม่เคยถูกถาม
  - fetch บน `Workers` (4 พร้อมกัน): worker decode ด้วย `ImageCache` ที่ใช้ร่วมกับหน้าต่าง (ไม่เกิน 1024 px ต่อด้าน, frame แรก)
    แล้วรอขนาดจริง: เล็กกว่า `LEGIBLE_PIXELS` (32 px — favicon 16 px เลอะที่ขนาด face) หรือ decode ไม่ได้ → `Lacking`; image
    ที่ decode แล้วถือไว้จน UI โหลด bytes เดียวกัน (cache ตาม content) จึง decode ครั้งเดียว
  - worker เริ่มไม่ได้ → `Unreached` ทันที (ลองใหม่ตามเวลา) แทนการค้าง `Fetching`; `is_settled` รอ logo ที่กำลังอ่านหรือถาม
- **face (`ore_ui::face::Face`)** — logo ที่ decode เสร็จ: บนวงกลม `Scheme::logo_ground` (ขาวทั้งสอง theme เพราะ logo
  ส่วนใหญ่ทำมาบนพื้นขาว) ขอบ 1 pt `border_muted`, เว้นขอบใน 18 % ของขนาด face, `SurfaceFit::Fit`; ไม่งั้น initials บน gradient ของ `Tint` ของคนนั้น; ซ่อนจาก
  assistive technology ทั้งคู่ (ชื่ออยู่ข้าง ๆ); feature ขอ `logo(email)` จาก host (`MessageListHost` / `OverviewHost` / `ReaderHost`) จึงไม่รู้จัก
  เว็บหรือ disk
- **ปิด** — General › Reading › Show sender logos (`Choices::sender_logos`, default เปิด, `reading.sender-logos`): ปิด →
  `Forget` (ลืมทั้งใน memory และบน disk) ไม่มี domain ไหนถูกถามอีก face เป็น initials ทันที; เปิดอีกครั้ง → ถามใหม่ตั้งแต่ต้น
- **ลบ account** — `Forget` เช่นกัน: domain ที่ account นั้นได้ยินไม่ควรอยู่เกินมัน และ logo ไม่ได้เก็บตาม account จึงไปทั้งหมด
  (ที่ยังแสดงอยู่ถูกถามใหม่)

## ไฟล์แนบ (`reader/files`, `app/files`)

bytes ของไฟล์อยู่ในตาราง `file` ของ mail file (หรือใน save ที่ยังไม่ได้เขียน) ซึ่งมีแต่ disk thread ที่อ่าน: เปิดหรือบันทึก
จึงเริ่มด้วย disk thread เขียนไฟล์ออกมาก่อนเสมอ

- **ชื่อบน disk** — `Attachment::file_name(Platform)` (`filename::on_disk`): ชื่อที่ clean แล้ว, ไม่มีชื่อ → "attachment",
  บน Windows แทนตัวที่ file system ไม่รับ (`<>"|?*`) ด้วย `-` และใส่ `_` หน้าชื่อ device (`CON`, `nul.txt`); chip,
  การประเมินความเสี่ยง และไฟล์ที่เขียนใช้ชื่อเดียวกันนี้ เพราะนามสกุลของมันคือสิ่งที่ระบบใช้เลือก app ที่เปิด
- **reader** — chip ต่อไฟล์ (ไอคอน · ชื่อ · ขนาด · ปุ่ม Save; tooltip บอกชื่อตามที่ส่งมาเมื่อการ clean เปลี่ยนมัน):
  กด chip = เปิด, ปุ่ม = บันทึก, context menu มีทั้งสอง และ Add to Assistant เมื่อผู้ช่วยอ่านไฟล์ชนิดนั้นได้ (ดูผู้ช่วย AI);
  ระหว่างบันทึก `Loader` ขนาดเท่าปุ่มแทนที่ปุ่ม (เปิดเขียน copy
  ใน disk เครื่องเองเสร็จในไม่กี่ ms จึงไม่แสดง); ไฟล์ที่ `file_risk::assess` บอกว่าเสี่ยง (run code, ไม่ใช่ชนิดที่ผู้ส่งบอก,
  เปิดเป็นหน้าเว็บ) ขึ้น dialog บอกเหตุผล — Cancel เป็น default เปิดได้ต้องกด Open Anyway เท่านั้น
  (`reader::ask_before_opening` เปิดคำถามโดยไม่เปิดไฟล์ สำหรับ scene `open-file`)
- **`Transfers`** (`app/files.rs`) — state machine ต่อการเปิด/บันทึก/พิมพ์หนึ่งครั้ง (`TransferId`; การพิมพ์คือการเปิดหน้า
  ของ printout ที่ disk เขียน, `Effect::Print`):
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

## สิ่งที่ server มี (`ore-core` `remote`, `store/sync.rs`, `store/listing.rs`)

ชื่อที่ server ให้เมลและ mailbox และ bookmark ว่าอ่านถึงไหนเป็นของ provider — core เก็บ เทียบ และส่งคืน ไม่อ่านข้างใน
(`RemoteRef`, `RemoteMailboxId`, `SyncCursor` เป็น `Arc<str>` clone ถูก)

- **scope** — `SyncScope::Account` (ทั้ง account ทีเดียว: Gmail history, demo) หรือ `Mailbox(ชื่อ)` (IMAP folder);
  แต่ละ scope มี `Progress { cursor, reached_end, caught_up }` ของตัวเอง — `caught_up`: เคยอ่านถึงปัจจุบันแล้ว สิ่งที่ change
  set ถัดไปนำมาจึง "มาถึง" หลังจากนั้น; false ตลอดการอ่านครั้งแรก (อ่านของที่มีอยู่แล้ว) และหลัง reset; `reached_end`: อ่าน
  ย้อนถึงฉบับแรกของ scope แล้ว ไม่มีเมลเก่ากว่านี้บน server
- **`ChangeSet::reading`** — change set บอกว่าอ่านมาอย่างไร: `Reading::On { more }` ต่อจากที่ scope อ่านถึง (`more` = server
  ยังมีอีก ให้อ่าน scope เดิมต่อ) หรือ `Reading::Back` ย้อนลงไปใต้ฉบับเก่าสุดที่อ่านแล้ว (`ChangeSet::older(scope)`): เมลเก่าที่ผู้ใช้
  ขอ (Load Older)
- **`MailStore::replace_mailboxes(account, Vec<RemoteMailbox>)`** — รายการจาก server คือ mailbox ของ account ตอนนี้: จับคู่ด้วย
  ชื่อบน server (เปลี่ยนชื่อ/ย้าย/เปลี่ยน role ได้ `MailboxId` เดิม), ที่ใหม่ได้ id ใหม่, ที่ไม่อยู่ในรายการหายไป
  - ปฏิเสธรายการที่ไม่มี Inbox หรือมีชื่อซ้ำ; รายการเดิมซ้ำ (ลำดับใดก็ได้) ไม่เปลี่ยนอะไร — ไม่มี revision ไม่มี journal
  - folder หาย → เมลที่ sync มาซึ่ง server เก็บไว้ที่นั่นที่เดียวหายไปด้วย (server เอาไปด้วย); label หาย → เมลเหลือใน label อื่น
    (ไม่มีเลย = All Mail); mailbox ที่ถูกเปลี่ยนเป็น role ที่ไม่ file อะไร (All Mail, Flagged) ปฏิบัติแบบเดียวกัน
  - เมลที่อยู่ที่นี่ที่เดียว (draft ที่เขียนที่นี่) ไม่หายเด็ดขาด: ย้ายไป mailbox ที่ตอนนี้ทำหน้าที่เดียวกัน หรือ Inbox
    (account แบบ folder) เมื่อไม่มี
  - role เปลี่ยน (folder กลายเป็น Trash) → เมลที่นั่นออกจากทุก list ด้วย role เดิมแล้วเข้าใหม่ด้วย role ใหม่ (`unindex` / `reindex`)
  - scope ของ mailbox ที่หายไปถูกลืม (`Changes::removed_progress`)
- **`MailStore::apply_changes(account, ChangeSet)`** — ทั้งชุดหรือไม่เลย: หา mailbox ทุกชื่อก่อนเปลี่ยนอะไร ชื่อที่ server
  ยังไม่ list → `StoreError::UnknownRemoteMailbox` (coordinator list ใหม่แล้วขอใหม่). ทำตามลำดับ field: `reset` →
  `upserts` → `placements` → `flags` → `changed` → `categories` → `vanished` → `came` → cursor
  - `came` — server ที่แยกเมลที่เพิ่งมาออกจากเมลเก่าที่ถูก file ใหม่ได้ (Gmail) บอกชื่อที่มา: ในฉบับที่ใหม่ต่อ Ore มีแค่นั้นที่ "มาถึง";
    `None` = ไม่บอก ถือว่ามาทั้งหมด
  - `changed` — `Change` ของแต่ละเมล (flag และ label ที่เพิ่ม/ออก) สำหรับ server ที่บอกแค่ว่าอะไรเปลี่ยน ไม่บอกว่าเมลเป็นอย่างไร
    ตอนนี้ (history ของ Gmail); วางทับ copy ที่นี่ ส่วนที่ไม่ได้เอ่ยถึงคงเดิม
  - `reset` — ชื่อใน scope หมดอายุ (IMAP UIDVALIDITY): ลืมเมลที่ scope ถือและ progress ของมัน (scope ทั้ง account ลืม
    ทุก scope ของ account); provider ที่ชื่อไม่เคยหมดอายุไม่ตั้ง
  - upsert ชื่อที่รู้จัก: ถ้าเนื้อหาเหมือนเดิม (`says_the_same`: ทุกอย่างยกเว้นที่ file, flag, preview; ไฟล์ที่ list ที่นี่แล้ว
    ไม่ขัดกับ server ที่ list ไม่ได้ — `Attachments::agrees_with`) อยู่ที่เดิม `MessageId` เดิม; ถ้าพูดอย่างอื่นแล้ว (draft ที่แก้บน server) เป็นอีกฉบับ — ฉบับเก่าออก (body ไปด้วย) ฉบับใหม่เข้าแทน
  - upsert สำเนาของเมลที่ส่ง — ตัวแทนที่ file ไว้ที่นี่ตอนส่ง (stand-in, `store/standing_in.rs`, หัวข้อส่งเมล) ออก (body และไฟล์ไปด้วย)
    สำเนาของ server เข้าแทนด้วย `MessageId` ใหม่ เพราะ body ของ id หนึ่งไม่เคยเปลี่ยน (reader และ disk ถือตามนั้น). รู้จักกันด้วยชื่อบน
    server ที่ตัวแทนถืออยู่แล้ว (`SyncState::stand_ins` บอก provider ว่าฉบับไหนยังรอคำบอกของ server: Gmail ส่งด้วย Message-ID ของมันเอง)
    ไม่มีชื่อก็ด้วย Message-ID (`stand_in_for` หาผ่าน index ของ Message-ID, `Threads::carriers`, ไม่ไล่ทุกฉบับ และไม่ว่าอยู่ conversation ไหน). แทนได้เฉพาะสำเนาที่
    server file ไว้ใน Sent: ส่งถึงตัวเองแล้วฉบับใน Inbox มาก่อน ฉบับใน Sent ยังอยู่. draft ของ
    Ore ไม่มี Message-ID จึงไม่ถูกแทน; เมลที่มีชื่อบน server แล้วไม่ถูกแทนด้วยชื่ออื่น (ส่งถึงตัวเอง = สองฉบับ)
  - ฉบับที่ให้ที่แก่อีกฉบับซึ่งเป็นเมลเดียวกันสำหรับผู้ใช้ (`store/succession.rs`: ตัวแทน → สำเนาของ server, ชื่อเดิมที่พูดอย่างอื่นแล้ว)
    ทิ้งมรดกไว้ให้ (`give_way` → `inherit`): request ที่ขออยู่, การเปลี่ยนที่รอ, snooze, การปิดเสียง — สิ่งที่ผู้ใช้ทำกับมันจึงไม่หายไปกับ id เก่า
  - flag ที่ server ของ account ไม่มีคำให้ (`Provider::flags_unsaid`: ตอบแล้ว/ส่งต่อแล้ว บน Gmail) คงอยู่ตามที่ Ore มีเมื่อเมลถูก list ซ้ำ
  - สำเนาของ draft ที่เขียนที่นี่ (`Header::draft_id` จาก `X-Ore-Draft-ID`, `drafts_copy` → `DraftsCopy`) — ชื่อใหม่ใน Drafts ที่ draft id
    ตรงกับ draft ของ account นี้: `Of` = เป็นสำเนาของมัน (draft ยังไม่มีสำเนา หรือสำเนาหายในชุดเดียวกัน ขณะ upload ที่ไม่รู้ผลเดินทางอยู่),
    `Stray` = สำเนาที่ upload ซึ่งไม่เคยได้คำตอบทิ้งไว้ (`servers.strays`: account + draft id, จำไว้เท่าที่ Ore เปิดอยู่ และจาก upload ที่ลองแล้ว
    เมื่อเปิดใหม่) → ถูก `doom` ไม่กลับมาเป็น draft ของเมลที่ส่งหรือทิ้งแล้ว, `Apart` = draft ที่เขียนบนเครื่องอื่นหรือแก้ที่อื่น → เป็นเมลของตัวเอง ไม่มีฝั่งไหน
    ถูกลบทิ้ง; ที่ mailbox อื่น (draft ที่ถูกทิ้งลง Trash หรือส่งไปแล้วที่อื่น) เป็นเมลธรรมดา. ระหว่าง upload draft ที่นี่ชนะ: ชื่อที่รู้จักมาอีกครั้งยังเป็นของ
    draft (แสดงแค่ flag และที่ file), สำเนาหาย → ลืมแค่สำเนา (upload ใหม่), `reset` → ลืมสำเนาของ draft ทุกอันแต่ draft อยู่; ไม่มี upload ค้าง
    สำเนาหาย = draft ถูกลบที่อื่น → ออกจากที่นี่ด้วย
  - ชื่อที่รู้จักของ draft ที่เขียนที่นี่ถูก list อีกครั้งแต่ไม่ใช่ draft แล้ว (ส่งจากที่อื่น) หรือถูกแก้ที่อื่นหลัง upload ล่าสุด → `Apart`: ฉบับของ server
    เข้าแทน ไม่เหลือ draft ให้ส่งซ้ำ (ที่นี่มี save ใหม่กว่าค้างอยู่ → draft ไปต่อโดยไม่มีสำเนานั้น). server ส่วนใหญ่ให้ชื่อใหม่ทุกครั้งที่ draft
    ถูกแก้ แต่ Outlook แก้ในที่ชื่อเดิม (`Provider::changes_drafts_in_place`) จึงเทียบ `Wording` (ผู้รับ หัวเรื่อง และต้นข้อความตามที่
    server บอก) กับที่ list ครั้งแรกหลัง upload; แก้เฉพาะท้ายข้อความยาว ๆ จึงยังมองไม่เห็นจากการ list
  - Message-ID เก็บและส่งกลับ (In-Reply-To, References) ตามตัวอักษรที่ผู้ส่งเขียน เทียบกันแบบไม่สนตัวเล็กใหญ่ (`same_message_id`):
    บาง client จับ conversation ด้วยตัวอักษรตรงกันเท่านั้น; เมลที่เก็บไว้ก่อนนี้เรียนตัวเขียนจริงเมื่อ server list มันอีกครั้ง
  - mailbox ที่เนื้อหาตามส่วนที่เหลือ (Starred, All Mail) ใน header ถูกข้าม — flag บอกว่า Flagged มีอะไร
  - `flags`/`placements` ของชื่อที่ไม่อยู่ที่นี่ข้ามไป (มาทั้งฉบับทีหลัง); `vanished` ชนะทุก field
  - cursor `None` = คงเดิม (ทั้ง progress: ไม่มีอะไรเปลี่ยน); `reached_end` พบแล้วพบตลอดจน reset; มี cursor และ
    `Reading::On { more: false }` → `caught_up` (ถึงปัจจุบันแล้ว อยู่อย่างนั้นตลอด batch ของการอ่านครั้งถัดไปจน reset);
    `Reading::Back` ย้ายแค่ cursor (ฉบับเก่าสุดที่อ่านถึง) และ `reached_end` — `caught_up` คงเดิม, ไม่ reset
  - คืน `Applied { inserted, arrived }` — `inserted`: เมลที่เข้ามาทั้งฉบับตามลำดับที่ server ให้ ทั้งที่ใหม่สำหรับ Ore และที่แทนฉบับ
    ชื่อเดิม (ไม่นับที่มาแล้วหายในชุดเดียวกัน) สำหรับดึง body ล่วงหน้า; `arrived`: ฉบับที่ใหม่สำหรับ Ore เมื่อ change set อ่าน*ต่อ*จาก scope ที่
    `caught_up` อยู่แล้วและไม่ reset และ `came` ไม่บอกว่าอยู่มาก่อน — ฉบับที่ Ore ได้มาข้าง ๆ sync (`servers.beside`: เปิด conversation,
    ค้น) มาถึงเมื่อ sync บอกว่ามันมา ครั้งเดียว; การอ่านครั้งแรก (แม้ถูกตัดกลางคันแล้วอ่านต่อ pass หลัง), reset และการอ่านย้อน
    (`Reading::Back`, อยู่บน server มาตลอด) จึงไม่มีเมลมาถึง: สิ่งที่อาจเป็น new mail (`ore_core::new_mail`)
- **`older_mail(scope)`** — `(account, SyncScope)` ที่ list ของ `scope` แสดงซึ่ง server ยังมีเมลเก่ากว่าที่นี่ (มี cursor และยังไม่
  `reached_end`): Flagged ไม่มี (flag อยู่บนเมลที่อ่านมาแล้ว); All Inboxes/All Sent: mailbox ที่ role ตรง หรือ scope ทั้ง account;
  All Mail: ทุก scope ยกเว้น Trash/Junk; mailbox หนึ่ง: scope ของมัน หรือ scope ทั้ง account (mailbox role All Mail ไม่นับ
  Trash/Junk, role Flagged ไม่มี)
- **`ServerCopy { reference, mailboxes, flags, wording }`** — สิ่งที่ server บอกล่าสุด เก็บข้างเมล (`Servers`, เหมือน draft) ไม่อยู่ใน
  `Message` ที่ UI อ่าน; เมลแสดง = copy ⊕ สิ่งที่ยังขอ server อยู่ (หัวข้อถัดไป) — เปลี่ยนแค่ copy ไม่ขยับ `revision`
- **`sync_state(account, scope)`** — `SyncState { progress, known, let_go, stand_ins }`: known = ชื่อเมลของทั้ง account หรือที่ server
  file ใน mailbox นั้น ให้ provider บอกได้ว่าอะไรหายจาก server; let_go = ที่ลบถาวรที่นี่แล้ว server ยังอาจมี: `lacks` = ไม่มีที่นี่และไม่ใช่ที่ลบ,
  `wants` = ควร list เมื่อเจอ (`lacks` หรือเป็นตัวแทน)
- เมลที่อยู่ที่นี่ที่เดียวไม่มีชื่อบน server จึงไม่มี change set ไหนแตะ ยกเว้นตัวแทนใน Sent ที่ให้ที่แก่สำเนาของ server (ข้างบน)

### เมลที่อาจไม่ตรงกับ server (`store/doubt.rs`)

sync รู้แค่สิ่งที่ server บอกว่าเปลี่ยนตั้งแต่อ่านครั้งก่อน: สิ่งที่พลาดไปครั้งหนึ่งไม่มีใครบอกอีก. เมลที่อาจพลาดจึงถูกจดเป็น `Doubt`
(ใน memory อย่างเดียว ไม่มีใน database) แล้วอ่านใหม่จาก server ทั้งฉบับ ในคิวเดียวกับ request ของ account

- **`Beside { scope, as_of }`** — เมลที่การค้น/conversation นำมา *ข้าง ๆ* sync (`take_found`) ขณะ scope อ่านถึง `as_of`: sync
  ที่กำลังเดินทางไม่รู้ว่า Ore มีฉบับนี้ จึงทิ้งการเปลี่ยนของมัน. การอ่านต่อครั้งถัดไป (`read_on(account, scope, now)`, สิ่งที่
  `Effect::Sync` เริ่มจาก) เป็นครั้งแรกที่ sync รู้จักมัน: เริ่มจาก `as_of` พอดี → ไม่พลาดอะไร จบ; เริ่มจากที่อื่น → `Due`.
  คำค้นที่มาถึงช้ากว่า sync ไม่ทับเมลที่ sync นำมาแล้ว และไม่พาฉบับที่ลบถาวรที่นี่ระหว่างที่มันเดินทางกลับมา (`take_found` เก็บเฉพาะฉบับที่
  ยังไม่มีและไม่อยู่ใน `doomed`)
- **`doubt_unlike(account, &Survey, now)`** — `Survey { standings, lacking }` (`RemoteRef` → `Standing { mailboxes, flags, category }`
  และชื่อที่ Ore ขาดทั้งที่ควรมี) คือ server บอกว่าเมลทั้งหมดของมันเป็นอย่างไร; ฉบับที่ต่างจาก `ServerCopy` (ไม่ใช่จากที่แสดง: สิ่งที่ผู้ใช้เปลี่ยนแล้วรอขออยู่ไม่ใช่ความต่าง) หรือไม่อยู่ในนั้น
  → `Due`. survey อ่านทีละหน้าขณะเมลยังเปลี่ยนอยู่ จึงไม่ถูกเชื่อให้เปลี่ยนหรือลบอะไรเอง แค่ชี้ว่าฉบับไหนต้องอ่านใหม่; `lacking` (ใหม่กว่า
  ฉบับเก่าสุดที่อ่านย้อนถึง หรือติดดาว: Flagged แสดงทุกฉบับไม่ว่าเก่าแค่ไหน) → `Lacking`; ที่เก่ากว่านั้นเป็นเรื่องของ Load Older
- **`Due(Stage)` / `Lacking(Stage)`** — มีที่นี่แล้วอาจไม่ตรง / ไม่มีที่นี่ (sync นำมาก่อน → หายสงสัย); `claim_doubtful` แจกครั้งละไม่เกิน 20 ฉบับเป็น `Job::Reread` ของมันเอง (`requests_due` นับด้วย) เมื่อไม่มีอะไร
  ของผู้ใช้รอขออยู่: สิ่งที่ผู้ใช้ทำได้คำตอบก่อนเสมอ และปิดแอปไม่ต้องรอการอ่านใหม่. ที่เกินรอชุดละ 30 วินาที ให้ quota ของ server เหลือ
  สำหรับสิ่งที่ผู้ใช้ทำ; `answer_doubtful`: อ่านแล้ว/ปฏิเสธ → หายสงสัย, `Later` → ลองใหม่แบบ request อื่น

## สิ่งที่ขอ server (`ore_core::{change, request}`, `store/requests.rs`)

ทำที่นี่แล้วเห็นทันที (local-first); server รู้ทีหลัง. `MailStore::apply(&intent, now)` / `undo(&undo, now)` เปลี่ยนสิ่งที่
แสดงเหมือนเดิม แล้วจดว่าเมลที่ sync มานั้นยังไม่ได้ขอ server — ทุกการเปลี่ยนวิ่งผ่าน `place` ทางเดียว

- **`Change<M>`** — สิ่งที่การเปลี่ยนทำ ไม่ใช่ที่ที่มันทิ้งเมลไว้: flag ที่ set/clear (ตัวอื่นคงเดิม) + `Refile`:
  `To(mailboxes)` สำหรับ folder (เมลอยู่ทีละ folder การย้ายจึงบอกที่ปลายทาง) หรือ `Labels { add, remove }` (label อื่นคงเดิม).
  `Change::between(จาก, ถึง, organization)` / `applied_to(placement)`; `named` แปลงเป็นชื่อบน server ตอนขอ
- **เมลหนึ่งมีอย่างมากสองอย่าง** — `Request { change, stage }` ที่กำลังขอ server (ขอแล้วคือสิ่งที่ขอเป๊ะจนกว่า server ตอบ)
  และการเปลี่ยนที่ *รอ* อยู่หลังมัน ซึ่งไม่เก็บเป็น change แต่คำนวณ: รอ = `between(copy ⊕ request, ที่แสดง)`; store จดแค่
  เวลาที่เปลี่ยนล่าสุด (`waiting_since`). จึงได้ฟรีว่า: undo ภายในเวลา hold → ไม่มี traffic; undo หลังขอแล้ว → ขอเปลี่ยนกลับ;
  หลายการเปลี่ยนต่อเมลเดียว → ขอครั้งเดียว; server เปลี่ยนเองตรงกับที่รอ → ไม่ต้องขอ
- **server เปลี่ยนข้างใต้** (`apply_changes`, คำตอบ, การปฏิเสธ, listing) — คำนวณการเปลี่ยนที่รอจากฐานเดิมก่อน แล้ววางทับ
  ฐานใหม่ (`show_over`): flag ที่ตั้งที่นี่คงอยู่ไม่ว่า server เปลี่ยนตัวอื่นอย่างไร; ปฏิเสธ → ทิ้ง request เมลกลับไปแสดงตาม server
  พร้อมสิ่งที่รอวางทับ (rollback อัตโนมัติ ไม่ต้องเก็บ snapshot)
- **`HOLD` (5 s)** — การเปลี่ยนรอก่อนขอ server พอให้กด Undo ทัน; DeleteForever ไม่รอ (undo ไม่ได้); `end_hold(now)` จบการรอของ
  ทุกการเปลี่ยนและทุก draft ที่รอ upload เมื่อผู้ใช้หันไปจาก Ore หรือปิดมัน (ที่รอลองใหม่รอต่อ)
- **`claim(account, now) -> Vec<Call>`** — สิ่งที่ถึงเวลา: การเปลี่ยนที่พ้น hold และไม่มี request นำหน้า กลายเป็น request;
  request/การลบที่ถึงรอบ; รวมเมลที่ขออย่างเดียวกันที่ try เดียวกันเป็น `Call { account, work, references, tries }` เดียว
  (`Work::Change(Change<RemoteMailboxId>)` หรือ `DeleteForever`). แจกครั้งเดียวจนกว่าจะ `answer`
- **`answer(&call, Outcome, now)`** — `Done { renamed }` → ทำลงใน copy (ชื่อใหม่ เช่น IMAP move ด้วย COPYUID; ถ้าคำบอกของ
  server ใต้ชื่อนั้นมาก่อนแล้ว ฉบับนั้นยืนแทนและฉบับที่มาซ้ำออก) | `Later` → ลองใหม่ทีหลัง (15 s เท่าตัวถึง 1 ชม.
  เหมือน outbox, `retry::wait_after`) | `Refused` → ทิ้ง. คำตอบของสิ่งที่เมลไม่ได้ขออยู่แล้ว (ลบ, แทนที่, try อื่น) ไม่ทำอะไร
- **`Stage`** state machine (`request::step`): `Due { at, tries }` ⇄ `Asked { since, tries }` ด้วย `Tick`, `Later`, `Hurry`
  (`hurry(account, now)` ตอนทางไป server เปิดอีกครั้ง), `Again(now)` (เปลี่ยนอีกครั้งระหว่างรอ: `Due` ที่ถึงก่อน `now + HOLD`
  เลื่อนไปที่นั่น — save ติด ๆ กันจึงไปครั้งเดียว; `Asked` ไม่เปลี่ยน); เปิด Ore ใหม่ `Asked` → `Due` ทันทีเป็น retry (`tries > 1`
  บอก provider ให้ตรวจก่อนทำซ้ำในที่ที่ทำสองครั้งไม่เท่ากับครั้งเดียว)
- **คำตอบที่ไม่มีวันมา** (`store/lost.rs`) — worker ที่หยุดกลางงาน: `lose_answers(account, now)` ให้ทุกอย่างที่ `Asked` ของ account
  (request, การลบ, upload, เมลที่สงสัย) เป็น `Later` — ไม่งั้นมันค้างจนปิด Ore และการเปลี่ยนต่อ ๆ มาของเมลเดียวกันรออยู่หลังมัน
- **ลบถาวร** — เมลออกทันที ชื่อบน server เข้า `doomed` (account + ชื่อ) จน server ลบ: upsert ของชื่อนั้นถูกข้าม (ไม่กลับมา
  ระหว่างรอ), `vanished` = ไม่ต้องลบแล้ว, ย้ายที่ได้ชื่อใหม่ระหว่างนั้น → ลบด้วยชื่อใหม่, ปฏิเสธ → coordinator อ่านเมลนั้น
  จาก server ใหม่. ชื่อหนึ่งเป็นของเมลที่นี่หรือของที่ลบแล้ว ไม่ใช่ทั้งสอง: upload ที่ตอบว่าเก็บไว้ใต้ชื่อที่ถูก `doom` เอาชื่อนั้นคืน (`saved`) และ
  database ที่มีทั้งสองอย่างเปิดได้โดยทิ้งการลบ (`restore_doom`) — ฝั่งที่ผิดได้คือลบน้อยไป ไม่ใช่ลบสำเนาเดียวของ draft. `Deletion`: `Asked(Stage)` → server ทำแล้ว: ลบจริง → ลืม, เก็บไว้ใน Trash ของมันเอง (`Provider::keeps_deleted`:
  Gmail) → `Trashed { since }`: ยังหายไปจากที่นี่ตราบที่มันอยู่ใน Trash (`stays_deleted`; ไม่งั้น sync ถัดไปเอามันกลับมาใน Trash), ถูกหยิบออกจาก
  Trash ที่อื่น → กลับมา, ลืมหลัง `TRASH_KEPT` (45 วัน: Gmail ลบเองที่ 30)
- เมลหายจาก server หรือถูกแทน → สิ่งที่ขออยู่ไปด้วย; mailbox ที่หาย/กลายเป็น role ที่ไม่ file อะไร → request หรือการเปลี่ยนที่รอ
  เสียเฉพาะส่วนที่เอ่ยถึงมัน (`Change::without`; flag และ label อื่นยังไป); `requests_due(account)` บอกเวลาที่ควรมา claim ครั้งถัดไป; `pending_work` นับสิ่งที่ยังไม่ถึง server
  (Settings ถามก่อนลบ account)

## Sync ต่อ account (`ore_core::sync`, `ore-sync`, `app/sync`)

ทุก account มี state machine ตัวเดียว (`sync::step(&mut State, Event, now) -> Effect`) ที่ตัดสินว่าทำอะไรต่อ ไม่แตะ store
ไม่แตะ network; `ore_sync::Syncing` อยู่ระหว่างมันกับ store; worker ของ account ทำงานที่ต้องคุยกับ server ทีละ `Job` ผ่าน
`Session` ของ provider

- **pass** — งานทีละอย่างบน worker:
  - full pass: `hurry` ทุกอย่างที่รอลองใหม่ (full pass ขอ server ทุกอย่าง; ยกเว้น pass หลังหยุดพักที่ request เป็นตัวหยุด) → list mailbox → อ่านแต่ละ scope ตามลำดับที่
    session ให้ ทีละ change set (`more` = อ่าน scope เดิมต่อ). มา `FULL_PASS_EVERY` (5 นาที) หลัง pass ก่อนจบ, เมื่อผู้ใช้ขอ
    (`Refresh`: Get Mail, ให้ credential), เมื่อทางไป server อาจเปิดอีกครั้ง (`Reconnect`) และเมื่อหยุดพักจบ
  - request ที่ถึงเวลา (`Due`) ไปก่อนงานถัดไปของ pass (ระหว่าง batch ก็ได้) หรือเป็น pass สั้นของมันเองระหว่าง full pass
    แล้วกลับไปพักอย่างเดิม; full pass ที่ถูกขอระหว่างทำงานเริ่มเมื่อ pass นี้จบ (เว้นแต่ pass นี้เป็น full pass ที่ยังไม่ list)
  - `Order` ของ pass — `HandOverFirst` ตามปกติ; `Perform` เป็นตัวที่หยุดทุกอย่าง หรือ worker หยุดไป (`State::restarted`) → pass
    ถัดไป `ReadFirst`: อ่านทุก scope ก่อนแล้วค่อยส่ง request — การเปลี่ยนเดียวที่ server ทำหลุดทุกครั้งจึงไม่กันเมลใหม่. scope
    สุดท้าย (Gmail มี scope เดียว) อ่านไปแล้ว batch หนึ่งแต่ยังมีต่อ (`more`) → กลับเป็น `HandOverFirst`: สิ่งที่ผู้ใช้ทำไม่รอการอ่านยาว ๆ จนจบ
  - change set ที่เอ่ยถึง mailbox ที่ store ไม่รู้จัก (`Unlisted`) → list ใหม่แล้วอ่าน scope นั้นอีกครั้งเดียว; ซ้ำอีก → ข้าม scope
  - server บอกเองว่า scope หนึ่งเปลี่ยน (`Pushed(scope)`, จาก watch) → ระหว่างพักเป็น pass สั้นที่อ่าน scope นั้นแล้วกลับไปพัก
    อย่างเดิม (full pass ถัดไปยังถึงเวลาเดิม); ระหว่าง pass อ่านอีกครั้งหลังงานที่วางไว้ — ครั้งเดียว, ไม่ซ้ำกับที่วางไว้แล้ว และไม่
    เพิ่มถ้า pass นี้จะอ่านทุก scope อยู่ดี; ระหว่างหยุดพัก / `SignedOut` ไม่สนใจ; pass สั้นที่อ่านมันไม่ได้ → บอกใน `skipped` ของ
    `Last::Synced` และ full pass ถัดไปมาภายใน `READ_AGAIN_AFTER` (30 s) ถ้า full pass ก่อนอ่าน scope นั้นได้ (อ่านไม่ได้ทั้งสองครั้ง →
    ตามรอบปกติ ไม่วน)
  - ผู้ใช้ขอเมลเก่ากว่าที่นี่ของ scope หนึ่ง (`Older(scope)` → `Effect::Older`) → ระหว่างพักเป็น pass สั้นที่อ่านย้อนหนึ่ง batch แล้ว
    กลับไปพักอย่างเดิม; ระหว่าง pass อ่านย้อนเป็นงานถัดไป ก่อน scope อื่น — ครั้งเดียว; ขอเพิ่มทีละ batch (ไม่อ่านย้อนต่อเอง);
    `Unlisted` → list ใหม่แล้วลองอีกครั้งเดียว; ล้มแบบไม่หยุดทุกอย่างไม่ข้าม scope ไม่เปลี่ยนสถานะ account (เป็นเรื่องที่ผู้ใช้ได้ยิน
    ไม่ใช่สถานะของ account); ระหว่างหยุดพัก / `SignedOut` ไม่สนใจ; `State::loads_older(scope)` = ยังจะอ่านย้อนใน pass นี้
  - `State::synced_at` — เวลาที่ full pass ล่าสุดจบโดยไปถึง server (`Last::Synced`) ขณะ account ยังอยู่ตรงที่มันทิ้งไว้ (พัก
    หรือ pass สั้นระหว่างนั้น); `None` ระหว่าง full pass, หยุดพัก, `SignedOut`, หรือ pass ล่าสุด list ไม่ได้ — สิ่งที่ watch ใช้รู้ว่า
    เริ่มใหม่ได้เมื่อไร
- **ล้มเหลว** — `ServerError` บอกว่าหยุดอะไร (`stops_all`):
  - `Refused` / `Garbled` หยุดแค่สิ่งนั้น: scope ข้ามไปและ pass ทำต่อ (`Last::Synced { skipped }`), list ไม่ได้ → pass ล้ม
    (`Last::Failed`) รอ full pass ถัดไป, call → `Outcome::Refused`
  - `Unavailable` / `RateLimited` / `SignInRefused` หยุดทุกอย่าง: `Paused` นานขึ้นเท่าตัวทุกครั้งที่ล้มแบบเดียวกันติดกัน
    (30 s→10 นาที, 2 นาที→30 นาที, 15 นาที→6 ชม.) จนกว่า job หนึ่งจะสำเร็จ; ระหว่างหยุดไม่ทำอะไร — `Refresh` จบได้ทุกแบบ,
    `Reconnect` จบเฉพาะ `Unavailable` และนับความล้มเหลวใหม่ตั้งแต่ต้น (ทางใหม่ไม่รับโทษของทางเก่า) แต่ไม่ลองถี่กว่า
    `TRY_AGAIN_AFTER` (5 s) หลังล้ม: มาก่อนนั้น → หยุดพักจบเมื่อครบ. `Reconnect` ระหว่าง job → ถ้า job นั้นล้ม ลองใหม่ใน 5 s
  - `Reach` ของ pass — `Lost { streak }` (ทางไป server ปิดอยู่ก่อน pass นี้หรืออาจปิดไป: เพิ่งเปิด Ore, จบการหยุดพัก,
    `SignedOut`, `Reconnect`) หรือ `Reopened` (`Reconnect` มาระหว่าง job) จน full pass หนึ่งไปถึงท้าย → `Held`. job ที่สำเร็จล้างแค่ `streak`: server ที่ตอบ list แล้วหลุดทุกครั้ง
    ที่อ่านยังถือว่าหลุดอยู่. `Syncing::finished` เห็น `State::lost_server` เปลี่ยนเป็น false → `store.hurry_outbox`: เมลใน outbox
    และสำเนาที่รอลองใหม่ (ถึงชั่วโมง) ไปทันที. `Refresh` ขณะ server ตอบอยู่แล้วไม่เร่ง: SMTP ที่ไม่รับรหัสซึ่ง IMAP รับ
    จะถูกถามซ้ำไม่จบ
  - `NoCredentials` → `SignedOut` รอผู้ใช้ (`Refresh`)
- **`Status`** — สิ่งที่ผู้ใช้เห็นของ state (`State::status`): `Checking` (ระหว่าง full pass เท่านั้น — request สั้น ๆ ไม่นับ),
  `Updated(at)`, `Failed(why)` (pass ล้ม หรือข้าม scope ไป), `Paused { why, until }`, `SignedOut`
- **`Session`** — สิ่งที่ Ore ขอ server ทุกชนิด, blocking บน worker ทีละ call: `mailboxes`, `scopes` (เรียงตามความสำคัญ),
  `sync(scope, state)` → `ChangeSet` เดียว (`more` เมื่อ server ยังมีอีก), `older(scope, state)` → batch ใหม่สุดของเมลที่เก่ากว่า
  ฉบับเก่าสุดที่อ่านถึง (`Reading::Back`; ชื่อที่ server เปลี่ยนชุดแล้วหรือ cursor ที่อ่านไม่ออก → ชุดว่าง: sync ถัดไปอ่านใหม่),
  `perform(call)` → ชื่อใหม่, `refetch(refs)` → เมลตามชื่อ อ่านใหม่ (`vanished` เฉพาะที่ server บอกว่าไม่มีแล้ว; server ที่ไม่ยอมบอก
  → `Refused` ไม่ใช่หายไป), `survey()` → `Survey` ว่าเมลทั้งหมดบน server เป็นอย่างไรตอนนี้ (`None` = server
  แบบนี้ไม่บอก: ค่า default; Gmail และ demo บอก), `source(ref)` → เมลทั้งฉบับ
  (RFC 5322: เนื้อหาและไฟล์; IMAP `BODY.PEEK[]`, Gmail `format=raw`, Graph `$value`), `save_draft(save, source)` → เก็บ draft
  ใน Drafts ด้วย flag ของมัน แล้วลบสำเนาที่มันแทน (ที่หายไปแล้วข้ามไป) คืนชื่อใหม่ (IMAP APPEND + ลบ, Gmail drafts),
  `search(search, found)` → หน้าหนึ่งของการค้นบน server ทีละ part (ดู ค้นบน server), `search_thread(thread)` → สิ่งที่ server
  มีของ conversation หนึ่งซึ่ง Ore ไม่มี (ดู conversation ที่เหลือจาก server), `senders` → address ที่ account ส่งในนามได้
  ตามที่ server จด (`None` = server แบบนี้ไม่ list: ค่า default; `Provider::lists_senders`: Gmail)
- **`Transport`** — สิ่งที่ส่งเมลของ account ผ่าน server (SMTP ข้าง IMAP, API ของ Gmail/Microsoft), blocking บน worker ส่งเมล:
  `send(&Built)`; server ที่เก็บสำเนาของสิ่งที่ส่งเอง (`Provider::keeps_sent`: Gmail, Microsoft, demo) มีสำเนาใน Sent (มี Bcc)
  ให้ sync ถัดไปเจอ และคืนชื่อที่ server เก็บสำเนานั้นไว้ (`Option<RemoteRef>`; มีแต่ Gmail API ที่บอก); SMTP ไม่เก็บ → `file_sent(&Built, sent)` file สำเนา (อ่านแล้ว, มี Bcc) ใน Sent ของ server หลังเมลไปแล้ว
  เว้นแต่มีเมลที่ Message-ID เดียวกันอยู่แล้ว (try ก่อนหน้า หรือ server ที่เก็บเองอยู่ดี) — ขอกี่ครั้งก็ file ครั้งเดียว.
  `SendError`: `TurnedBack(ServerError)` (ไม่ได้ไป) / `Uncertain` (server รับแล้วคำตอบไม่มา) → `failure()`: `stops_all` →
  `Failure::Later`, `Refused`/`Garbled` → `Refused`, `Uncertain` → `Uncertain`; `wants_sign_in()` เมื่อ server ไม่รับ
  credentials (หรือไม่มี: `ServerError::wants_sign_in`)
- **`run(session, Job) -> Done`** — `List` → `Listing { mailboxes, scopes, senders }` (`list`: senders ที่อ่านไม่ได้ด้วยเหตุที่
  ไม่หยุดทุกอย่างเป็น `None` ให้ alias ที่มีอยู่คงไว้; ที่หยุดทุกอย่างทำให้ list ล้ม); `Perform { calls, saves }` ส่งทีละ
  call แล้ว upload ทีละ draft (สร้าง bytes บน worker: `build(copy, Purpose::Draft, stamp)`) จนเสีย server ไป (`Reach`):
  `Unavailable` ครั้งเดียวยังสงสัยอยู่ (อาจล้มเพราะสิ่งนั้นเอง) สิ่งถัดไปเป็นตัวบอก, สองครั้งติดกันหรือความล้มเหลวอื่นที่หยุดทุกอย่าง →
  ที่เหลือเป็น `Later` โดยไม่ได้ลอง; draft ได้ `SaveReply`: `Saved(ชื่อ)` | `Later` | `Refused(why)`; การลบที่ถูกปฏิเสธถูกอ่านกลับ
  (`ReadBack`: refetch + mailbox ตอนนี้ ให้รู้จักที่ที่มัน file) — อ่านกลับไม่ได้ → `Later` (ขอลบใหม่ ถูกปฏิเสธอีก แล้วค่อย
  อ่านกลับ) เมลจึงไม่หายจากที่นี่เงียบ ๆ; `Reread(refs)` อ่านเมลที่สงสัยใหม่พร้อมกันทีเดียว ถูกปฏิเสธ → ทีละฉบับ ให้ฉบับที่ server
  ไม่ยอมบอกไม่ขวางฉบับอื่น (`Reread { answers: Vec<DoubtAnswer>, failure }`: `Read(ReadBack)` | `Later` | `Refused`)
- **`Syncing`** — `wake(store, now)` (request ที่ถึงเวลา แล้ว `Tick`), `handle` (ทำสิ่งที่ step ขอจาก store: `hurry`,
  `claim` + `claim_saves` → `Perform`, ว่างทั้งคู่ → `claim_doubtful` → `Reread`, ว่างอีกก็ `Performed` ทันที, `read_on`),
  `finished(store, done, now) -> Turn` (เอาผลเข้า store: `replace_mailboxes` + `list_senders` เมื่อ listing มี senders (`take_listing`), `apply_changes` — `UnknownRemoteMailbox` คือ `Unlisted`, `answer`, `answer_save`; สิ่งที่ store ไม่รับเป็น
  `Garbled`; request ที่ถึงเวลาระหว่าง job ถูกจดไว้ให้ไปก่อนงานถัดไป) → job ถัดไป + `inserted` (เมลใหม่สำหรับ Ore) + `arrived`
  (ที่มาถึง: อาจเป็น new mail) + `refused` (call ที่
  server ปฏิเสธพร้อมเหตุผล) + `unsaved` (draft ที่ server ไม่ยอมเก็บพร้อมเหตุผล — เฉพาะเมื่อ store รับการปฏิเสธนั้น: save
  ใหม่ระหว่างทางไปต่อแทน ไม่มีอะไรต้องบอก);
  `next_wake(store)` เวลาที่ต้องปลุก (request ที่ถึงเวลานับเฉพาะเมื่อ state สนใจ: `heeds_due`); เมลที่อ่านย้อนไม่อยู่ใน
  `inserted` (ไม่ดึงล่วงหน้า)
  - เมลเก่า — `Syncing` จำว่าที่ผู้ใช้ขอแต่ละ scope เป็นอย่างไร (`older(scope)` → `Older::Loading` | `Older::Failed(why)`):
    `load_older(store, scope, now)` → `Loading` จนอ่านแล้ว (หายไป) หรือ `Failed` เมื่อ step ที่จบมันล้ม หรือ account หยุดพัก /
    `SignedOut` (ขอระหว่างนั้น → ล้มทันทีด้วยเหตุผลนั้น); `retry_older` = ขออีกครั้งหลังล้ม: จบการหยุดพัก / รอ sign in ก่อน
    (`Refresh`) แบบที่ Get Mail ทำ; `forget_failed_older()` เมื่อผู้ใช้หันไปดูเมลอื่น
- **`Watch`** — รอให้ server บอกเองว่าอะไรเปลี่ยน บน connection และ thread ของมันเอง: `watch(&WatchHandle, news: FnMut(SyncScope))
  -> Unwatched` บอก scope ของทุกการเปลี่ยนจนกว่าจะถูกหยุด หรือ server/connection ล้ม; `Unwatched`: `Stopped` |
  `Unsupported` (server ไม่บอกอะไรเลย — watch ใหม่ก็ไม่ดีกว่า) | `Failed(ServerError)` (watch ทีหลังอาจดีกว่า)
  - `WatchHandle` — ถือ watch จาก thread ไหนก็ได้ (clone = watch เดียวกัน): `Phase` = `Going` | `Wanted` (ถามทันที) |
    `Waiting(HangUp)` | `Stopped`; watch ลงทะเบียนสิ่งที่มันรอ (`hang_up_with`), `stop()` วางสายสิ่งนั้น *หลัง* ปล่อย lock ของตัวเอง
    (hang-up ที่ต้องรอ lock ของ watch จึงไม่ deadlock กับ watch ที่กำลังดู `is_stopped`) — watch จบทันทีไม่ต้องรอ server พูดครั้งหน้า;
    หยุดก่อนลงทะเบียน → วางสายทันทีที่ลงทะเบียน
  - server ที่ไม่เคยบอกเอง (Gmail, Outlook) ถูกถามด้วย `ask_on(handle, news, look)`: รอบน `Condvar` ของ handle ตาม `Pace`
    (`CLOSE` 15 s ขณะผู้ใช้อยู่ที่ Ore, `EASY` 45 s ขณะไม่อยู่; `set_pace` ที่ถี่ขึ้นถามทันที); ถามไม่ถึง (`Unavailable`) → ปล่อยผ่าน
    แล้วถามใหม่ตามรอบ, ความล้มเหลวอื่น → `Failed`
- **`demo::DemoServer`** — mail server ใน memory: อ่านเป็น scope เดียว (ทั้ง account), ทุกการเปลี่ยนได้ version ถัดไป,
  cursor = version ที่อ่านถึง; ส่งเมลที่เปลี่ยนหลัง cursor ทีละ batch (เปลี่ยนก่อนมาก่อน), `vanished` จาก `known` เมื่ออ่านถึงท้าย,
  cursor ที่ server ไม่เคยให้ → reset (ไม่บอก vanished: ลืมของเดิมอยู่แล้ว). `window(n)` = server ที่อ่านครั้งแรก list แค่ n ฉบับใหม่สุด
  (ตามเวลาที่มา แล้วชื่อ): cursor `<version> <วินาที> <ชื่อ>` จำฉบับเก่าสุดที่อ่านถึง, อ่านต่อข้ามเมลที่ไม่รู้จักซึ่งเก่ากว่านั้น,
  `older` ให้ batch ใหม่สุดที่เก่ากว่านั้น จนถึงฉบับแรก (`reached_end`). เก็บเมลทั้งฉบับ: header + source. handle เดียวกันเปลี่ยน server แบบที่อุปกรณ์อื่นทำ
  (`put` / `put_whole` พร้อม source, `change`, `delete`, `list`; `change_unsaid` = เปลี่ยนโดยไม่มี sync ไหนบอก), `protect` (ไม่ยอมเปลี่ยน/ลบ), `fail_with` (ทุก call เจอ
  ความล้มเหลว), `calls`. `transport()` ส่งผ่าน server: file สำเนาใน Sent (`adding_bcc`, อ่านแล้ว, เวลาจาก Date, ชื่อ `filed-<version>`
  ที่ไม่เคยมีใคร) และเมลที่ส่งถึงตัวเอง (`receiving_at(address)`) เข้า Inbox อีกฉบับ (ไม่มี Bcc, ยังไม่อ่าน); ไม่มี Sent หรือ
  ไม่มี Date → `Refused`; ไม่เคยทิ้งเมลไว้ในความไม่แน่นอน; `file_sent` file สำเนาแบบเดียวกันเมื่อ Sent ยังไม่มี Message-ID
  นั้น. `save_draft` file draft แบบเดียวกัน (เวลาที่ save) แล้วลบสำเนาที่มันแทน; mailbox ที่ไม่ list → `Refused`.
  `watch()` → `DemoWatch` ได้ยินทุกการเปลี่ยนจากที่อื่น*หลัง*ที่มันถูกสร้าง (`put`/`change`/`delete` ที่เปลี่ยนอะไรจริง — สิ่งที่ Ore
  ขอเองมันรู้อยู่แล้ว) เป็นข่าวของ `SyncScope::Account`; รอบน `Condvar` ของ server, hang-up ถือ lock ของ server ก่อน notify จึงไม่
  หลุดระหว่างดูกับรอ; สิ่งที่เปลี่ยนก่อน server ล้มยังบอกก่อน แล้ว `fail_with` จบ watch ด้วยความล้มเหลวนั้น; `silent()` = server
  ที่ไม่บอกอะไร (ไม่มี IDLE): ทุก watch จบ `Unsupported` ทันที
- **`gmail::GmailSession`** — account บน Gmail ผ่าน Gmail API (`GmailAccount::new(http, tokens, timer, address)` → `session()` +
  `transport()` + `watch()` ที่ใช้ access token ชุดเดียวกันและ quota ชุดเดียวกัน) ขอผ่าน `google::Google` ที่ Gmail กับ Google
  Calendar ใช้ร่วมกัน:
  ทุก request มี bearer token, 401 → `AccessTokens::rejected` แล้วขออีกครั้ง; 403 ที่ไม่อนุญาต (ด้านล่าง) ขออีกครั้งด้วย token ใหม่
  เฉพาะเมื่อผู้ใช้ sign in ใหม่หลังได้ token นั้นมา (`AccessTokens::renewed_since`: refresh token ที่เก็บตอนนี้ไม่ใช่ตัวที่แลก
  token นั้นมา — token เดิมของการ sign in ก่อนหน้าไม่มีสิ่งที่เพิ่งอนุญาต); คำขอที่ถูกปฏิเสธไม่ได้ทำ ขออีกครั้งจึงทำอย่างมาก
  ครั้งเดียว; 404 = ไม่มี (ให้ผู้เรียกตีความ), 401 และ 403
  `insufficientPermissions` / `ACCESS_TOKEN_SCOPE_INSUFFICIENT` (ใน `errors` หรือ `details`) หรือที่ไม่ให้ Ore เข้า account เลย
  (`SHUT_OUT`: ผู้ดูแล domain, API ที่ไม่เปิดให้ client) → `SignInRefused`, 429/403
  จำกัดอัตรา → `RateLimited`, 408/5xx → `Unavailable`, 413 → `Refused` (ใหญ่เกิน), ที่เหลือ → `Refused` ด้วยข้อความของ Google
  เฉพาะเมื่ออ่านเหตุผลของ API ออก ไม่งั้น `Unavailable`; หน้าเว็บที่มาแทนคำตอบ (`is_page`: proxy, network ที่ต้อง sign in) →
  `Unavailable` ไม่ว่า status ใด — การปฏิเสธทำให้สิ่งที่ผู้ใช้ทำถูกถอน จึงต้องเป็นคำของ API เอง — ทุกข้อความเป็นคำของ API
  ที่ขอ (`Service`: ชื่อ, สิ่งที่เข้าถึง, สิ่งที่ผู้ใช้อนุญาต, `Budget`); การอ่านหลายฉบับเป็น `multipart/mixed` batch ทีละ 20
  จับคู่คำตอบด้วย Content-ID, ฉบับที่ได้ 401 ขอเดี่ยวอีกครั้ง (แลก token), ถูกจำกัดอัตราขออีกครั้งเป็น batch ของมันเอง
  หลัง account รอ (รวมไม่เกิน `TRIES` รอบ), 5xx ของฉบับเดียวขออีกครั้งเดียวโดยไม่ให้ account รอ: Gmail บรรยายฉบับนั้นไม่ได้
  ไม่ใช่ถูกขอเร็วเกิน (`gmail::api`, `gmail::batch`). batch มีแต่ GET (`batch::Item` เป็นการอ่านเท่านั้น):
  Gmail ทำ request ใน batch พร้อมกัน แต่ละฉบับเห็น account อย่างที่เป็นก่อนฉบับอื่น การเปลี่ยนที่ทำพร้อมกันจึงทับกันเอง
  (ดู `changing`)
  - quota (`quota`) — Google ให้แต่ละ account ใช้ได้กี่ unit ต่อนาที นับในนาทีที่เพิ่งผ่านไป (sliding window): Gmail 6,000
    unit (`messages.get` แบบ `full`/`raw` = 60, `minimal`/`metadata` = 20, `messages.list` = 5, `history.list` = 2,
    `messages.modify` = 5, `messages.batchModify` = 50, batch = ผลรวมของ request ข้างใน; ตาราง `gmail::api::cost`), Google Calendar 600 request; Ore ใช้ 9/10 (`Budget::under`). ทุก request ของ
    account จากทุก worker หักจาก `Quota` เดียว (`Arc` ใน `Google` ที่ clone ไปทุก session/transport/watch): ไม่มีที่ว่าง → รอบน
    worker ที่ขอ (`Timer::wait`, app ให้ `WorkerClock`: `format::now` + `thread::sleep`) จนส่วนเก่าพ้นนาที. ถูกปฏิเสธเพราะขอเร็วเกิน
    (429, 403 `rateLimitExceeded`/`userRateLimitExceeded`…) ทั้งที่คุมแล้ว (copy อื่นของ Ore ใช้ quota เดียวกัน) → ทุก request ของ
    account รอ 1 วินาที เท่าตัวทุกครั้งที่ติดกัน (สูงสุด 64 วิ + เศษวินาทีตามเวลาที่ถูกปฏิเสธ), request ที่ส่งไปก่อนช่วงรอไม่เพิ่ม
    มัน, request ที่ส่งหลังจากนั้นแล้วผ่าน → เลิกรอ (state machine `quota::step`: `Standing::Clear` / `Held`); request ที่ถูก
    ปฏิเสธขออีกครั้งหลังรอ รวมไม่เกิน `TRIES` (6) ครั้ง แล้วจึงเป็น `RateLimited` ให้ account หยุดพัก
  - label (`labels`) — place ของ Gmail (Inbox, Important, Sent, Drafts, Spam, Trash) + label ของผู้ใช้ (ซ้อนด้วย `/`) เป็น mailbox
    ตาม id, Starred เป็น Flagged (ไม่อยู่ใน mailbox ของเมล: เป็น flag), All Mail ได้ id ของ Ore เอง (`ore:all-mail`, Gmail ไม่มี
    label นี้); Unread/Starred/Drafts → flag; category (`CATEGORY_PERSONAL/PROMOTIONS/SOCIAL/UPDATES/FORUMS`) ไม่เป็น mailbox แต่เป็น
    `Header::category` ของเมลแทนที่ Ore เดา (`categories::of`; ไม่มี label หมวด = Primary, ไม่เดา); chat และ mark อื่นของ Gmail ไม่นับ. `Labels` ถือรายการ
    label ของ session: อ่านครั้งแรกที่ต้องใช้, ใหม่ทุก `mailboxes` และเมื่อเมลเอ่ยถึง label ที่ไม่เคยได้ยิน (`placing` → `Places`); ที่ยังไม่
    อยู่ในรายการหลังถามแล้ว = ถูกลบไปแล้ว: ไม่ file อะไร และไม่ถามถึงอีก (Gmail ยังเอ่ยชื่อ label ที่ลบแล้วใน history)
  - cursor (`cursor`) — `gmail2:<history>:<ms ของฉบับเก่าสุด|->:<ที่เหลือ>[:<id ที่ Gmail บรรยายไม่ได้>,…]`; ที่เหลือ (`Left`): `0` =
    ไม่มี อ่าน history ต่อ, `<n>` = การอ่านครั้งแรกเหลืออีก n ฉบับ, `gap@<ms|->` = เมลที่มาระหว่างที่ Gmail ไม่เก็บ history เหลือตั้งแต่เวลานั้นลงไป;
    `gmail1:` (จากก่อน Ore อ่านหมวดของ Gmail) → sync ครั้งถัดไปถามหมวดของเมลที่มีทั้งหมดครั้งเดียว (`categories::sorted`: list ทีละหมวดด้วย
    `labelIds`, ที่ไม่อยู่ในหมวดไหน = Primary) ไปพร้อม history แล้วเขียน `gmail2:`; cursor ที่ session นี้ไม่ได้เขียน → reset แล้วอ่านใหม่ (ที่เดียว
    ที่ Gmail reset)
  - อ่าน (`reading`) — scope เดียว `SyncScope::Account`. ครั้งแรกจด history id ของ profile ก่อน แล้ว list ใหม่สุดทีละ 50
    (`includeSpamTrash`) จนครบ 200 (`Reading::On { more }`); ต่อจากนั้นอ่าน history ทุกหน้าตั้งแต่ cursor แล้วพับรวมเป็นผลสุดท้ายทีเดียว
    (`history::Fold`) — เมลไม่เคยแสดงสถานะที่ history แค่ผ่านไป ซึ่งจะทิ้งการเปลี่ยนที่ผู้ใช้รอขออยู่หรือจบ snooze
    - `messagesAdded` → `came` และดึงถ้า Ore ต้องการ (`SyncState::wants`), `messagesDeleted` → `vanished`,
      `labelsAdded`/`labelsRemoved` ของเมลที่มี → `ChangeSet::changed` จาก `labelIds` ของ record นั้น (record สุดท้ายของแต่ละ label
      ชนะ), หมวดเปลี่ยนหรือหลุดจาก DRAFT (ส่งแล้ว) → ดึงทั้งฉบับด้วย, ของเมลที่ไม่มี → ดึงเมื่อถูก file ใหม่ ติดดาว หรือออกจาก Spam/Trash.
      Google รับประกันแค่ id ของเมลใน record กับ `labelIds` ที่เปลี่ยน ไม่รับประกัน label ทั้งหมดของเมล จึงขอเฉพาะที่รับประกัน (`HISTORY_FIELDS`)
    - เมลที่ต้องดึงเกิน 50 (`Fold::batch`) — ที่เพิ่งมาไปก่อน ใหม่สุดก่อน แล้วจึงที่เหลือตามลำดับ record: archive พันฉบับบนมือถือไม่กันเมลใหม่.
      ที่เพิ่งมายังเหลือ → cursor อยู่ที่เดิม, ไม่งั้นตัดที่ขอบ record แล้วอ่านต่อ (`more`); การเปลี่ยนของเมลที่มีลงทั้งหมดทันที
    - history ที่ Gmail ไม่เก็บแล้ว (404: ปิด Ore ไว้เกินราวสัปดาห์) → ตามให้ทัน (`catch_up`) ไม่ reset: จด history id ใหม่ก่อน แล้วถามว่าทั้ง
      account เป็นอย่างไร (`surveying::standings`) → ที่ file, flag, หมวดของทุกฉบับที่มี และ `vanished` ของที่ไม่อยู่แล้ว, แล้วอ่าน history
      ต่อจากเลขที่จด. ที่มาระหว่างนั้น list ทีละ batch (`read_gap`: ถึงฉบับเก่าสุดที่อ่านย้อนไว้) เฉพาะครั้งที่ history ไม่มีอะไรใหม่ ช่องว่างยาวแค่ไหน
      จึงไม่กันเมลใหม่; ฉบับในช่องว่างที่ history พามาก่อนถึงตาของมันนับว่ามาถึงเหมือนกัน. เลขที่จดเท่ากับเลขปัจจุบันของ account แล้ว Gmail ยังตอบ
      404 = ไม่มีอะไรเปลี่ยน ไม่ใช่ขาดช่วงอีกรอบ — snooze, การปิดเสียง, เมลเก่าที่ Load Older มา และ
      body ที่ดาวน์โหลดแล้วอยู่ครบ
    - ฉบับที่ Gmail บรรยายไม่ได้ (5xx เฉพาะฉบับ, JSON ที่อ่านไม่ออก) ไม่กันฉบับอื่น: จำ id ไว้ใน cursor (`Failing { id, came }`) แล้วถามใหม่ทุก
      sync; ล้มทุกฉบับจากห้าขึ้นไป หรือค้างเกิน 50 = Gmail ล้มเอง → sync ล้มทั้งครั้ง. ในการอ่านครั้งแรกและ `older` ปล่อยให้ survey หา
    - `older` = list `before:` วินาทีของฉบับเก่าสุด (+1, ข้ามที่มีแล้ว) ทีละ 50; header จาก `format=full` ที่ขอเฉพาะ field ที่ list ใช้
      (`messages`: payload ไม่มี body → `listing::listed` แบบเดียวกับเมลที่อ่านทั้งฉบับ); `source` = `format=raw`
  - ทั้ง account เป็นอย่างไร (`surveying`) — id ของทุกเมล แล้ว id ใต้ label ที่บอกอะไร (place, flag, หมวด) ทีละ label
    (`messages::under`: `messages.list` + `labelIds`, 500 ต่อหน้า, 5 unit) ประกอบเป็น label ของแต่ละฉบับ → `Survey`; `lacking` = ที่ไม่มีที่นี่
    ซึ่งใหม่กว่าฉบับเก่าสุดที่อ่านย้อนถึง (`after:`) หรือติดดาว, ว่างขณะ cursor ยังมีที่เหลือให้ list; ไม่อ่านเมลสักฉบับ:
    10,000 ฉบับใช้ไม่กี่ร้อย unit
  - เปลี่ยน (`changing`) — `Call` หนึ่งเป็น `Relabel { add, remove }` (flag เป็น Unread/Starred, ที่เหลือ file เมล รวม Spam
    และ Trash ที่เป็น label ธรรมดา), Sent/Drafts/All Mail ไม่ส่ง (Gmail file เอง), `Refile::To` เอาออกจากทุก label ที่ file เมล
    นอกจากที่ย้ายไป, `DeleteForever` → draft ลบจริงด้วย `drafts.delete` (scope `gmail.modify` ทำได้; ที่อยู่ใน Trash แล้วก็หาเจอ
    ด้วย `includeSpamTrash`), เมลอื่นเข้า Trash ออกจาก Spam และ Inbox (scope นั้นลบถาวรไม่ได้, Gmail ลบเองหลัง 30 วัน: `Deletion::Trashed`);
    ส่งเป็น request เดียวต่อ call: เมลเดียว `messages/{id}/modify`, หลายฉบับ `messages/batchModify` (ไม่เกิน 1,000 ฉบับต่อครั้ง)
    — ห้ามแยกเป็น request ต่อฉบับใน batch: Gmail ติด label ที่ conversation ด้วย และเอาออกจาก conversation เมื่อเมลฉบับสุดท้าย
    ที่มีมันเสียมันไป, request ที่ทำพร้อมกันแต่ละฉบับเห็นฉบับอื่นยังมี label อยู่ conversation จึงค้างใน Inbox ของ Gmail (ที่แสดง
    เป็น conversation) ทั้งที่ไม่มีเมลไหนอยู่ใน Inbox แล้ว; ทำซ้ำไม่เกินครั้งเดียว, Gmail ไม่เปลี่ยนชื่อเมล; เมลที่หาย: `modify`
    ได้ 404 → ข้าม, `batchModify` ถูกปฏิเสธ (404 / `Refused`) → ถามว่ายังมีฉบับไหน (`messages::held`, GET `minimal` ใน batch)
    แล้วขอใหม่กับฉบับที่ยังมี (ชุดเล็กลงทุกรอบ), ทุกฉบับยังอยู่ → คำปฏิเสธนั้น; ถูกปฏิเสธเพราะ label ที่ถูกลบไปแล้ว → list label ใหม่
    ตัดที่หายออกจาก `remove` แล้วขออีกครั้ง (label ที่จะ *ใส่* หายไป → ปฏิเสธตามเดิม); draft = upload `/drafts` แล้วลบ draft ที่มันแทน
    (หา id ของ draft จาก `drafts.list`); Gmail ไม่รับ flag พร้อม draft (`Provider::flags_kept`: อ่านแล้ว ไม่ติดดาว) ดาวจึงขอทีหลังแบบการเปลี่ยนอื่น;
    reply (draft และที่ส่ง) ได้ `threadId` ของเมลที่ตอบ (`rfc822msgid:` ของ In-Reply-To, หาไม่เจอ → ของ References ก่อนหน้าทีเดียว
    `{…}` ไม่เกิน 20 อัน: เมลที่ตอบอาจถูกลบไปแล้ว)
  - send-as (`senders`) — `GET /settings/sendAs` (ได้ด้วย `gmail.modify`): ไม่มี entry หลัก → `Garbled`; alias = ที่ไม่ใช่ address
    หลักและ Gmail verify แล้ว (`verificationStatus` ไม่ใช่ `pending`), ชื่อจาก `displayName` (trim), `replyToAddress`,
    `treatAsAlias` (ไม่มี = จริง) → `is_own`; อ่านทุก `List` (`GmailSession::senders`); `confirm(api, from)` ก่อนส่งจาก address
    อื่นที่ไม่ใช่ของ account เอง (address หลัก Gmail ส่งได้เสมอ จึงไม่ถาม) อ่านรายการทุกครั้ง (เปลี่ยนได้ใน settings ของ Gmail): address
    ที่ไม่อยู่ในรายการหรือรอ verify → `Refused` พร้อมเหตุผลที่บอกว่าแก้ที่ไหน (Gmail จะส่งในนาม address หลักแทนเงียบ ๆ),
    รายการที่หยุดทุกอย่าง → error นั้น, ที่อ่านไม่ได้ด้วยเหตุอื่น → ส่งต่อ (ให้ Gmail ตัดสิน)
  - `GmailTransport` — `senders::confirm` ก่อน แล้ว upload `/messages/send` พร้อม Bcc ของ envelope (`adding_bcc`), Gmail เก็บใน Sent เอง (`file_sent` ไม่มี
    อะไรต้องทำ) ด้วย Message-ID ของ Gmail แทนของ Ore จึงคืน `id` ในคำตอบเป็นชื่อสำเนา (คำตอบอ่านไม่ออก = ไปแล้วแต่ไม่รู้ชื่อ); ไม่มีคำตอบหลังส่ง (`FetchError::Unanswered`) หรือ Gmail ล้มกลางทาง
    (5xx ที่ไม่ใช่ 503 หรือการจำกัดจำนวน) → `SendError::Uncertain` เพราะเมลอาจไปแล้ว, ต่อไม่ติดหรือ 503 → `TurnedBack(Unavailable)`
  - ค้น (`searching`) — `SearchQuery` เป็นคำค้นของ Gmail (กลุ่ม OR เป็น `{…}`, `-` = ไม่เอา, field, `is:unread`, `is:starred`,
    `has:attachment`, วันที่เป็นวินาทีใน time zone ของผู้ใช้); AllMail ทั้ง account ไม่รวม Spam/Trash, Anywhere รวม, Mailboxes
    ค้นทีละ label (`labelIds`) เป็น part ของตัวเอง; ต่อ part ไม่เกิน limit ฉบับที่ไม่มีที่นี่ (ที่มีแล้วไม่นับ), token บอก label +
    page token ของ Gmail + จำนวนที่ครอบไปในหน้านั้น; เมลที่มาหลัง history ที่ sync อ่านถึงก็เป็น hit: sync บอกทีหลังว่ามันมา (`came`)
  - `GmailWatch` (`watching`) — Gmail บอกการเปลี่ยนผ่าน Pub/Sub เท่านั้น (desktop app ไม่มี address ให้มันส่งมา) จึงถามเอง:
    ตาม `Pace` (`ask_on`) อ่าน history id ของ profile (`fields=historyId`, request เล็กเดียว) ถ้าเลยที่ session อ่านถึงหรือที่บอกไปแล้ว
    → ข่าวของ `SyncScope::Account` ครั้งเดียว (`Heard { read, told }` ที่ session กับ watch ของ account เดียวกันใช้ร่วม: session ขยับ `read`
    เมื่อ `sync` ได้ cursor ใหม่, `sync` ล้ม → ลืม `told` ข่าวเดิมจึงถูกบอกอีกครั้งแทนที่จะรอ full pass)
  - `testing::Gmail` (test เท่านั้น) — Gmail ใน memory หลัง `Http`: label, เมล (source, label, thread, เวลา), label ของแต่ละ
    conversation (`thread_labels`: ติดเมื่อเมลใดได้ label, ออกเมื่อเมลฉบับสุดท้ายที่มีเสียมันไป), history, draft, `modify`,
    `batchModify` (ฉบับใดไม่มี → 404 ทั้ง request), batch (แต่ละ request เห็นเมลอื่นอย่างก่อน batch: แบบที่แย่สุดของการทำ
    พร้อมกัน), คำค้น (`finding`), send-as (`send_as`), token server; เปลี่ยนแบบอุปกรณ์อื่น (`put`, `relabel`, `delete`,
    `forget_history`, `remove_label` และ `relabel_unsaid` ที่ history ไม่บอก, `leave_first_history_page_empty`), `fail_with`,
    `cut_off`, `cut_off_uploads` (ตัดเฉพาะ upload), `fail_on` (ล้มเฉพาะเมลฉบับหนึ่ง); history ให้เฉพาะสิ่งที่ Google รับประกัน; `note(from)` = เมลที่ส่งได้จาก address นั้น
- **`graph::GraphSession`** — account บน Outlook.com / Microsoft 365 ผ่าน Microsoft Graph (`GraphAccount::new(http, tokens)` →
  `session()` + `transport()` + `watch()` ที่ใช้ access token ชุดเดียวกัน): ทุก request มี bearer token และขอ id ที่ไม่เปลี่ยนเมื่อ
  เมลย้าย (`Prefer: IdType="ImmutableId"`), 401 → แลก token ใหม่แล้วขออีกครั้ง (`api`); request หลายฉบับเป็น JSON batch
  (`$batch`) ทีละ 20 จับคู่คำตอบด้วย id, ฉบับที่ Outlook ปัดไปก่อน (429 ใน batch) ขอใน batch ถัดไปตราบที่แต่ละ batch ได้งาน
  อย่างน้อยหนึ่งฉบับ (`batch`); 404 = ไม่มี, 401 และ 403 ที่ปฏิเสธสิทธิ์ (request เดี่ยว) → `SignInRefused`, mailbox ที่ Graph
  ไปไม่ถึง → `Refused`, 413 → `Refused` (ใหญ่เกิน), 429 → `RateLimited`, 5xx → `Unavailable`, ที่เหลือ → `Refused` ด้วยข้อความ
  ของ Microsoft; request ที่สร้างของ (ส่ง, draft, ไฟล์) แล้วไม่มีคำตอบ → `Uncertain` (`Api::create`)
  - folder (`folders`) — แต่ละ folder เป็น mailbox ตาม id: role จาก well-known name (inbox, sentitems, drafts, deleteditems,
    junkemail, archive) ที่ขอใน batch เดียวกับ folder ชั้นแรก, ชั้นถัดไปขอจากทุก folder ที่มีลูกทีละชั้น; Outbox และ Sync Issues
    กับที่อยู่ใต้มันไม่นับ; เมลใน folder ที่ไม่ได้ list ไม่ใช่เมลที่ Ore แสดง (`Folders::shows`) จนกว่าจะ list ใหม่ (`mailboxes`)
  - เมล (`messages`) — header จาก field ของ Graph (ผู้ส่ง ผู้รับ subject preview, `isRead`/`flag`/`isDraft` → SEEN/FLAGGED/DRAFT)
    + Message-ID / In-Reply-To / References จาก MAPI property ที่ขอพร้อมกัน (และ `List-Unsubscribe`, `0x1045`, ที่บอกว่าเป็นเมล
    bulk ให้เดาหมวด); Graph ไม่บอกโครง MIME บอกแค่ว่ามีไฟล์
    (`Attachments::Unlisted`) ไฟล์ list เมื่ออ่านทั้งฉบับ
  - อ่าน (`reading`) — ทีละ folder (`SyncScope::Mailbox`; `Account` → `Refused`), cursor `graph1:` + JSON (`back` = เวลาของฉบับ
    เก่าสุดที่อ่าน, phase `Listing`/`FirstRound`/`Sweeping`/`Rounds`): ครั้งแรก list ใหม่สุดทีละ 50 จนครบ 200 แล้ว delta รอบแรก
    (ทุกฉบับใน folder: เอาที่มาระหว่าง list เข้า, ตั้ง flag ของที่มี) ตามด้วย sweep ทีละ 100 หาฉบับที่ออกจาก folder ไปโดยไม่เห็น;
    จากนั้น delta ทีละรอบ ทีละหน้า (500): ฉบับที่มีอ่าน flag ใหม่ (draft อ่านทั้งฉบับ: Graph แก้ draft ในที่), ฉบับที่ไม่มีและมาใน
    range ของ folder → list, เก่ากว่า → ปล่อยให้ Load Older, ที่หายจาก folder → หาตาม id: อยู่ folder อื่น (placement; ที่ออกจาก Drafts
    อ่านใหม่ทั้งฉบับ เพราะถูกส่งจากที่อื่นแล้วไม่ใช่ draft) หรือหายไป (`vanished`); รอบที่ Graph ลืมแล้ว (410) → เริ่มรอบแรกใหม่ (id ไม่เคย stale จึงไม่ต้องลืมอะไร); `older` = list ก่อน `back`
    ทีละ 50; `refetch` ตาม id; `source` = `$value`
  - เปลี่ยน (`changing`) — flag (`isRead`, `flag`) เป็น PATCH ทีละ batch ก่อน แล้ว `move` ทีละ batch (id เปลี่ยน → คู่ชื่อใหม่);
    `Refile::To` ต้องมี folder เดียว, label → `Refused`; `DeleteForever` → `permanentDelete`; เมลที่หายข้ามไป, ซ้ำได้ไม่เกินครั้ง
    เดียว. draft = สร้างใน folder ของ draft จาก source (MIME เป็น base64; Outlook ทำ draft ให้อ่านแล้วและไม่ flag จึง PATCH เฉพาะ
    เมื่อต่างจากนั้น) แล้วลบสำเนาที่มันแทน; ไม่มีคำตอบ → `Unavailable` (ฉบับที่สร้างไปแล้ว sync เจอตาม draft id)
  - `GraphTransport` — ส่ง source พร้อม Bcc ของ envelope (`adding_bcc`) ด้วย `sendMail`, Outlook เก็บใน Sent เอง (`file_sent` ไม่มี
    อะไรต้องทำ); request หนึ่งรับไม่เกิน `MOST_INLINE` (3 MB, base64 แล้วราว 4 MB): ข้อความที่ใหญ่กว่า → ลบ draft ที่การลองครั้งก่อน
    ทิ้งไว้ (Message-ID เดียวกันใน Drafts), สร้าง draft จาก source ที่ไม่มีไฟล์ (`ore_mime::builder::detach_files`: byte เท่ากับข้อความ
    เดียวกันที่สร้างโดยไม่มีไฟล์) และถ้ายังใหญ่เกินก็ไม่มีรูปที่ HTML แสดง (`detach_pictures`, `cid:` ใน HTML คงเดิม), เพิ่มรูป
    แล้วไฟล์ทีละชิ้น (`attaching::Part`: รูปไปพร้อม `isInline` + `contentId`; ไม่เกิน 3 MB ใน request เดียว, ใหญ่กว่า → upload
    session ทีละ 3.75 MiB ไป address ของมันโดยไม่มี token ของ account; ระหว่าง 3 MB กับ `LEAST_UPLOAD` 3 MiB ซึ่งเอกสารของ Outlook
    ไม่บอกว่านับหน่วยไหน session ถูกปฏิเสธ → ส่งใน request เดียว) แล้ว `send` draft นั้น; ไปไม่ครบ → ลบ draft
    (`TurnedBack`), `send` ไม่มีคำตอบ → `Uncertain`, ไม่มีทั้งไฟล์และรูปแล้วยังใหญ่เกิน → `Refused` โดยไม่ถาม Outlook; ไปแล้ว
    คืน id ของ draft นั้น (immutable id: คงเดิมเมื่อ Outlook ย้ายมันไป Sent) เป็นชื่อสำเนา. draft ที่ save ไปทางเดียวกัน
  - ค้น (`searching`) — `SearchQuery` เป็น KQL ใน `$search` (Outlook เรียงใหม่สุดก่อน ไม่เกิน 1,000 ฉบับ): field เป็น property
    (`from:`, `subject:`, `attachment:` …), กลุ่ม OR ในวงเล็บ, ที่ไม่เอาต่อท้ายด้วย `NOT` (ไม่เอาอย่างเดียว → `Refused`), ค่าที่มี
    syntax ของ KQL ใส่ quote (คำในภาษาใดก็ได้ไม่ต้อง); วันที่ขยายข้างละวัน (KQL เป็นวันเต็ม) แล้วตรวจถึงวินาทีที่แต่ละ hit, อ่าน/flag
    ค้นไม่ได้จึงตรวจที่ hit, query ที่มีแค่สองอย่างนั้น → `$filter` + `$orderby`; AllMail ทั้ง account ไม่รวม Junk/Deleted Items,
    Anywhere รวม, Mailboxes ทีละ folder เป็น part ของตัวเอง; เมลใน folder ที่ไม่แสดงไม่ใช่ hit; hit ที่ไม่มีที่นี่ใน range ที่ sync
    อ่าน folder แล้ว (หรือใต้ cursor ที่ session นี้ไม่ได้เขียน) = เมลใหม่ ปล่อยให้ sync; token `graph-search1:` + JSON ของ folder +
    link ของหน้า + จำนวนที่ครอบไปในหน้านั้น
  - `GraphWatch` (`watching`) — Graph บอกการเปลี่ยนด้วยการเรียก address (desktop app ไม่มี) จึงถามเอง: ตอนเริ่มและตาม `Pace` (`ask_on`) อ่าน
    `totalItemCount`/`unreadItemCount` ของทุก folder ที่แสดง (batch ละ 20) → ข่าวของแต่ละ folder ที่ตัวเลขขยับ
    (`SyncScope::Mailbox`); folder ที่หายทำให้ list folder ใหม่ในการถามครั้งถัดไป; หยุดก่อนเริ่ม → ไม่ถามอะไร
  - `testing::Graph` (test เท่านั้น) — Outlook ใน memory หลัง `Http`: folder (well-known `f-<name>`), เมล (source, folder, เวลา,
    อ่าน, flag, draft, ไฟล์), delta (`listing`), KQL (`finding`), batch (ไม่รักษาลำดับ, ปัดเมื่อ `busy`), upload session, `sendMail` /
    `send`, token server; เปลี่ยนแบบอุปกรณ์อื่น (`put`, `set_read`, `set_flagged`, `move_to`, `delete`, `remove_folder`,
    `forget_rounds`), `fail_with`, `fail_at`, `cut_off`, `cut_off_at`, `heal`; `note(files)` = เมลที่ส่งได้
- **app (`app/sync`)** — `Servers::session(account)` ให้ session ที่ยังไม่ทำงานจน worker ส่ง job ให้ (`None` = Ore ยังไปถึง
  server แบบนั้นไม่ได้ → account นั้นอยู่ที่นี่อย่างเดียว: `unreached`), `Servers::transport(account)` ให้ transport ที่ยังไม่
  ต่อจนเมลแรก (`None` = ยังส่งจาก account แบบนั้นไม่ได้); `Providers` ตาม `Account::provider`: demo → `DemoServer` ใน memory
  (อันเดียวกันตั้งแต่ครั้งแรกที่ขอ), iCloud/IMAP → `ImapSession` + `ImapTransport` (`SmtpServer` + `ImapServer`) ที่ sign in ด้วย
  `Credentials` ของ account จาก keychain ตัวเดียวกับ `Keys` (`Providers::reaching(keychain, clients, http)`, จาก
  `Outside::own`), Gmail ด้วย app password → `GmailImapSession` + `GmailImapTransport` ด้วย `Credentials` แบบเดียวกัน, Gmail → `GmailAccount` ต่อ account (อันเดียวกันตั้งแต่ครั้งแรกที่ขอ: session ของ worker, ของ download,
  transport และ watch ใช้ `AccessTokens` ชุดเดียว ที่แลกด้วย `RefreshToken` ใน keychain และนาฬิกา `format::now`) เมื่อ copy นี้
  เป็น client ของ Google, Outlook → `GraphAccount` ต่อ account แบบเดียวกันเมื่อเป็น client ของ Microsoft (ไม่มี client → `None`);
  `Outside::memory` (demo, scene, test) ไปถึงแค่ demo
  (`Providers::default()`); `Servers::revoker(account)` = วิธีขอ service เลิกให้สิทธิ์ Ore (`Revoker`: รับ secret ของ
  account แล้วเรียก service) เฉพาะ account ที่ `Provider::revocation()` เป็น `OnRequest` (Gmail) และ copy นี้เป็น client ของ
  service นั้น (`ore_oauth::revoke` ที่ endpoint `revoke` ของ `Client`), อย่างอื่น `None`; ทุก poll `Syncs` ตาม account ใน store (account ใหม่ได้
  `Syncing` + worker ของมันเอง บน `rune::task::serve`, account ที่ถูกลบปล่อย channel → worker จบหลัง job ที่ทำอยู่) แล้วรับ `Done`
  เข้า `finished` ส่ง job ถัดไป และ `wake` ตามนาฬิกา; ปลุกหน้าต่างครั้งเดียวที่ `next_wake` ที่เร็วสุด
  - Get Mail (⇧⌘N, เมนู Mailbox, ปุ่ม ⟳ บน toolbar ถัด New Message) → `Refresh` ทุก account; ปุ่มดับเมื่อไม่มี server ให้ถาม
    (`can_get_mail`) และ glyph เป็น loader ระหว่าง full pass ของ account ไหนก็ได้ (`is_checking_mail`) ที่นานถึง 1 s
    (`widgets::working_button`)
  - ทางไป server อาจเปิดอีกครั้ง (`app/sync/reconnecting`): เครื่องตื่นจาก sleep (`on_power`), network กลับมาหรือเปลี่ยน
    (`on_network_change` ขณะ online) → connection จากก่อนนั้นอาจตายแล้วโดยไม่มีอะไรบอก: `Servers::let_go` ทิ้งที่เก็บไว้ใช้ซ้ำ,
    ทุก watch ถูกปล่อย (`Watcher::let_go`) แล้ว `Reconnect` ทุก account และปฏิทิน
  - สิ่งที่ server ปฏิเสธ → notice ต่อ account (`Refused::told`): call ("… refused your change to a message, so it’s undone. …")
    และ draft ("… refused to keep your draft “…”, so it waits in the Outbox. …"); หยุดพักเงียบ ๆ (สถานะของ account
    บอกเอง)
  - worker ที่หยุดเอง (panic = bug ของ Ore) ปลุกหน้าต่างตอนจบ (`Waking` drop หลัง channel) → บอกผู้ใช้, account อยู่ใน
    `stopped` จน Get Mail เริ่ม worker ใหม่; job ที่ส่งไม่ถึง worker → `Job::failed` (call ที่ claim ไว้กลับเป็น `Later`), สิ่งที่
    ถามไปแล้วไม่มีคำตอบ → `store.lose_answers`; worker ใหม่เริ่มจาก `Syncing::restarted` (อ่านก่อน ส่ง request ทีหลัง): การเปลี่ยนที่
    ทำ worker หยุดทุกครั้งจึงไม่กันเมลใหม่
  - `is_settled` รอจนไม่มี account ไหนอยู่ระหว่าง pass หรือมีเมลกำลังดาวน์โหลด
  - เมลเก่า (`app/sync/older`) — `MessageListHost::older_mail()` รวมของทุก account ที่ Ore sync อยู่ซึ่ง server มีเมลเก่าของ
    scope ที่เปิด (`store.older_mail(scope)`): กำลังอ่านถ้ามีที่อ่านอยู่, รอ (`Waiting`) ถ้ามีที่ยังไม่ได้ขอ (server อื่นยังให้ได้ต่อ
    แม้ที่หนึ่งล้ม), ล้มถ้าที่ขอแล้วอ่านไม่ได้, `None` ถ้าไม่มี server ไหนมี; `load_older(again)` ขอทุก server ที่ยังไม่ได้อ่านอยู่
    (`again` = ผู้ใช้กด Try Again: ขอที่ล้มด้วย ผ่าน `retry_older`); เปลี่ยน scope (`open_scope`) → `forget_failed_older`
  - `SidebarHost::sync_status(account)` ← `Syncs::status` (`stopped` เป็น `Failed`; `unreached` ไม่มีสถานะ)
  - worker ทุกชนิด (`app/serving`) เริ่มด้วย `stream(name, session, wake, work)` (`Worker`: งานหนึ่งส่งผลกี่ชิ้นก็ได้
    แต่ละชิ้นปลุกหน้าต่าง, `Waking` ตอนจบ) generic ตาม session ที่ถือ (server เมลหรือ service ปฏิทิน); sync และดาวน์โหลดใช้
    `serve` (ผลเดียวต่องาน) บน `stream`, ค้นบน server ส่งทีละ part
- **ปฏิทิน (`app/sync/calendars`)** — `Servers::calendar(account)` ให้ `CalendarSession` ที่ยังไม่ทำงานจน worker ส่ง job
  (`None` = Ore ยังไม่เก็บปฏิทินของ account แบบนั้น: Outlook, iCloud, IMAP, Gmail ด้วย app password ซึ่งไปไม่ถึงปฏิทิน); `Providers`: demo → `DemoCalendar` ต่อ account
  (`demo::calendar`, อันเดียวกันตั้งแต่ครั้งแรก), Gmail → `GoogleCalendarAccount::session()` บน `GoogleAccount` ตัวเดียวกับ Gmail
  (`AccessTokens` ชุดเดียว, quota ของ Google Calendar ชุดเดียวต่อ account). `CalendarSyncs` อยู่ใน `Syncs` (ใช้ `Servers` และ wake ร่วม): ทุก poll ตาม account ใน `MailStore`
  (account ใหม่ได้ `calendar::Syncing` + worker `ore-calendar` ของมันบน `serving::serve`, account ที่หาย = ปล่อย worker และ
  `CalendarStore::remove_account` ทุก account ที่ store ปฏิทินมีแต่เมลไม่มี) แล้วรับ `Done`, ส่ง job ถัดไป; `next_wake` ของปฏิทิน
  รวมกับของเมลใน `SYNC_DUE` เดียว
  - Get Mail → `Refresh` ปฏิทินด้วย (และนับ worker ปฏิทินใน `can_refresh`); Refresh Calendars (⇧⌘N ขณะครึ่งปฏิทินแสดง,
    เมนู Calendar, ปุ่ม ⟳ บน toolbar ถัด + `header::refresh_button`, key `calendar-refresh`) → `refresh_all_calendars` ถามเฉพาะ service ของปฏิทิน; ตื่นจาก sleep → `Reconnect`, sign in ใหม่ของ account
    ที่มีอยู่ → `refresh_calendars(account)`
  - ผู้ใช้ดูปฏิทิน (สลับมาครึ่งปฏิทิน หรือหน้าต่างกลับมา focus ขณะครึ่งปฏิทินแสดง) → `Look` ทุก account
    (`look_at_calendars`) และ zone ถูกถามระบบใหม่ (`format::reread_zone`: jiff จำคำตอบไว้หลายนาที เครื่องที่ย้าย zone ระหว่าง
    ที่ผู้ใช้ไม่อยู่จึงเห็น "วันนี้" ใหม่ทันทีที่กลับมา ไม่ใช่อีกหลายนาที); ทุก poll ขณะครึ่งปฏิทินแสดง ถ้า `reading_window` ของหน้าเปลี่ยนจากที่ขอครั้งก่อน → `look_back` ทุก
    account (`look_back_in_calendars`) — ขอเฉพาะเมื่อหน้าเลื่อน ไม่ใช่ทุก frame: ช่วงที่อ่านไม่ได้จึงไม่ถูกขอรัว; สลับไปเมล
    ลืมหน้าที่ขอแล้ว กลับมาจึงขอสิ่งที่อ่านไม่ได้อีกครั้ง
  - ค้นบน service — `search_calendar_services(words)` ให้ `Syncing::search` ของทุก account (ปัญหาเป็น notice),
    `calendar_services_searched(words)` ให้ `(account, Searched)` ตามลำดับ account เฉพาะ account ที่มีปฏิทิน;
    `follow_calendars_now` (scene, test) ทำงานของปฏิทินจนนิ่งบน thread ที่เรียก
  - เพิ่มปฏิทินด้วย ID — `App::add_calendar(account, id)` (`CalendarHost::add_calendar`) ให้ `Syncing::add` ของ account นั้น;
    account ที่ไม่มี line ปฏิทินได้คำตอบทันที (`Unavailable`: "Ore isn’t keeping this account’s calendars up to date right
    now. Get Mail tries again."). ทุก poll `answer_added` ส่งทุกการเพิ่มที่จบ (`CalendarSyncs::take_added`: ของแต่ละ line +
    `given_up` ของ line ที่หยุดเองหรือถูกปล่อย ซึ่ง `give_up(worker_stopped())` ก่อน) ให้ `calendar_added` ของ feature: ทุกการขอ
    ได้คำตอบเสมอ sheet จึงไม่ค้างรอ. poll ที่เปลี่ยนอะไร, `remove_account` และ `make_calendar_choice` เรียก
    `ore_feature_calendar::follow`: sheet ที่สิ่งของมันหายไป (ปฏิทินของ Calendar Settings, account ของ Add Calendar) ปิดตาม,
    event ที่เลือกกับเมนูของมันถูกปล่อยเมื่อไม่มีหน้าหรือการค้นวาดมัน (หายไป, ปฏิทินซ่อน, หรือคำเชิญที่ปฏิเสธขณะ Show declined
    events ปิด) — ปุ่มและเมนู Event จึงไม่ทำกับ event ที่มองไม่เห็น
  - หาเวลา — `App::find_busy(account, query)` (`CalendarHost::find_busy`) ให้ `Syncing::find_busy` ของ account นั้น; ไม่มี line =
    ตอบทันทีด้วย `Unavailable` คำเดียวกับการเพิ่มปฏิทิน (`not_kept`). ทุก poll (และหลังขอ) `answer_found` ส่งคำตอบที่จบ
    (`CalendarSyncs::take_found` → `Found { account, query, result }`: ของแต่ละ line + `unasked` ของ line ที่หยุด ซึ่ง
    `give_up` ก่อน) ให้ `busy_found` ของ feature: Find a Time ได้คำตอบเสมอ ไม่ค้างรอ
  - `Setback` → notice ต่อ account หนึ่งประโยคต่อชนิด (`told`): ถูกลบที่อื่น ("… was deleted elsewhere, so your change is let
    go."), ไม่ถูกบันทึก (เก็บไว้ลองใหม่), kind ที่ account เก็บไม่ได้ (ไม่เสนออีก), ถูกปฏิเสธ (คำตาม `Work`: "refused to delete an
    event, so it’s back." …; หลายอันรวมเป็นจำนวน)
  - worker ที่หยุดเอง → บอกผู้ใช้ ("Ore stopped keeping …’s calendars up to date …"), account อยู่ใน `stopped` จน Get Mail;
    คำขอที่ถามไปแล้วแต่คำตอบไม่มีวันมา (worker หยุดกลาง `Perform`) กลับไปรอ (`store.lose_answers` = `Unreachable`; call
    ครั้งหน้าบอก `reached` ให้ดูก่อนว่าทำไปแล้วหรือยัง) และ Get Mail ถามมันใหม่ — ไม่งั้นมันค้าง `Asked` จนปิด Ore;
    `is_settled` รอจนไม่มีปฏิทินไหนอยู่ระหว่าง pass
- **demo provider (`app/sync/demo`)** — demo account แต่ละ account (`Provider::Demo`) ได้ `DemoServer` ของมันเองตั้งแต่ session
  แรก (sync และดาวน์โหลดใช้ server เดียวกัน); เมลตัวอย่างเป็นข้อมูลล้วน (`Sample`: ใคร, ถึงใคร, หัวเรื่อง, text/HTML, ไฟล์,
  เวลาจาก `fixture::DAY0`, flag, ตอบฉบับไหน) สร้างเป็น RFC 5322 ด้วย `builder::build` แล้ว list จาก source เดียวกัน
  (`ParsedMessage::listed`) header กับเมลทั้งฉบับจึงตรงกันโดยโครงสร้าง; ถึง/จากเจ้าของ account, ตอบต่อ conversation
  (In-Reply-To + References); Inbox, Drafts, Sent, Archive, Junk, Trash, Projects/Ore. อ่านครั้งแรกได้ 12 ฉบับใหม่สุด
  (`window(FIRST_READ)`, แบบหน้าแรกของ server จริง) ที่เหลือมาเมื่อเลื่อนไปถึง. server ลืมทุกอย่างเมื่อ Ore ปิด
  - ปฏิทิน (`demo::calendar`) — `DemoCalendar` ที่มีปฏิทินของเจ้าของ (primary, owner, เตือน 10 นาที, Meet), Team (writer) และ
    Holidays in Thailand (reader, Asia/Bangkok) ในสีของ Google; event (`calendar/events`) วางตามวันของสัปดาห์รอบวันที่ Ore เปิด
    ในโซนของผู้ใช้: standup วันธรรมดา (series ตั้งแต่สองสัปดาห์ก่อน, พุธนี้เลื่อนไปสาย, ศุกร์งดเพราะ offsite), design review ที่
    แขกตอบครบทุกแบบ, คำเชิญที่ตอบ ยังไม่แน่ใจ ปฏิเสธ และยังไม่ตอบ, 1:1 รายสัปดาห์, สองประชุมทับ review บนสองปฏิทิน, focus time,
    out of office สัปดาห์หน้า, working location ทุกวันธรรมดา, offsite ทั้งวันหลายวัน, วันเกิดรายปี, วันหยุดวันที่ตายตัวของไทยปีนี้กับ
    ปีหน้า (สงกรานต์สามวัน), ประชุมประจำของห้าสัปดาห์ และ project kickoff เมื่อสองปีก่อน (ก่อน horizon: พบได้ด้วยการค้นบน
    service เท่านั้น); คนเดียวกับเมลตัวอย่าง (Ploy, Mika, Anan), call ของ Meet ที่ service ทำ. ปฏิทินที่ account เพิ่มได้ด้วย
    ID (`with_shared`): ของ Ploy (`ploy@ore.example`: ทริปเชียงใหม่, หมอฟันวันอังคาร), ของ Mika (`mika@ore.example`: ลูกค้ามา
    ก่อนเที่ยงและ talk ตอนบ่ายวันอังคาร — วันของ design review ที่ Find a Time หลบให้) และ Lunch Club
    (`lunch.club@group.calendar.demo.example`: กินข้าวทุกวันพุธ) — ID อื่นถูกปฏิเสธด้วยคำของ `NOT_FOUND`; ปฏิทินของสองคนแรกบอก
    เวลาไม่ว่างของเขา ส่วน Anan (`example.org`) ไม่ได้แชร์
- **ดาวน์โหลด (`app/sync/downloads`)** — เมลทั้งฉบับจาก server ข้าง ๆ sync: `Downloads` ต่อ account มี worker และ session
  ของมันเอง (session ที่สองจาก `Servers`, เริ่มเมื่อเมลแรกถูกขอ) เมลที่เปิดจึงไม่ต้องรอหลัง sync ยาว ๆ; ทีละฉบับ, ที่ reader
  แสดงหรือ composer ตอบก่อน (`Wanted::Now`, ขอล่าสุดก่อน) แล้วที่ดึงล่วงหน้า (`Wanted::Ahead`, ตามลำดับ); worker อ่านด้วย
  ore-mime (`ParsedMessage::content`) นอก UI thread
  - source ของเมลตามที่ server เก็บ (`Downloads::want_source`, คิว `sources` มาก่อน body ทุกฉบับเพราะผู้ใช้รออยู่) คืนเป็น
    `Sourced` (bytes หรือเหตุผล) ไม่เก็บลง store — สำหรับ Download Message และ Forward as Attachment (`app/sources.rs`)
  - ทุกฉบับที่ขอได้ `Downloaded` กลับเสมอ (body หรือเหตุผล): เก็บไม่ได้, หายจาก server หรือจากที่นี่ระหว่างรอคิว (`GONE`),
    worker หยุด (`DOWNLOADS_STOPPED`) — reader และ composer ที่รอจึงไม่ค้าง
  - เก็บ: `set_body` + `set_file` เฉพาะไฟล์ที่ header ของ server บอก — header ของ server คือความจริงของแถวและไฟล์
    (`says_the_same` เทียบ attachments: ถ้าเอาของเมลทั้งฉบับมาแทน upsert ครั้งหน้าจะกลายเป็นเมลอื่นและ body หาย)
  - server ที่อธิบาย MIME tree ไม่ได้ (Microsoft Graph) ให้ header ที่ไฟล์ยังไม่ list (`Attachments::Unlisted { files }`:
    รู้แค่ว่ามีไฟล์ไหม — แถวยังแสดงคลิปได้); เมลทั้งฉบับ list ไฟล์ให้ครั้งเดียว (`MailStore::list_files` → `Listed`
    แล้วเก็บ bytes ทุกไฟล์) และ upsert ครั้งหน้าที่ยัง `Unlisted` ไม่ลบ listing นั้น (`agrees_with`). ดึงล่วงหน้าข้ามเมลที่มีไฟล์
    แต่ไม่รู้ขนาด (`Unlisted { files: true }`) เหมือนเมลที่ไฟล์ใหญ่
  - ไม่ลองเลยระหว่างที่ account รอผู้ใช้ sign in ใหม่ (`State::waits_for_sign_in`: `SignedOut`, หยุดพักเพราะ `SignInRefused`)
    — ทุก sign-in ที่ server ปฏิเสธพาเข้าใกล้การล็อก account; account ที่ worker หยุด → `Failed(STOPPED)`;
    account ที่ Ore ไปไม่ถึง / เมลที่อยู่ที่นี่อย่างเดียว → `Unavailable`
  - ดึงล่วงหน้า: pass ที่จบดี (`Resting`) ส่งเมลใหม่ของ pass (`Turn::inserted`) ผ่าน `worth_fetching`: ไม่เกิน 15 ฉบับ,
    ใน Inbox ก่อน ใหม่สุดก่อน แล้วที่เหลือ, ไม่เอาที่ทิ้งแล้ว (Trash/Junk) หรือไฟล์รวมเกิน 2 MB; pass ที่จบสั้นไม่ดึง
    (เมลที่มาถึงยังถูกบอกเมื่อ pass จบแบบไหนก็ได้: ดู เมลใหม่)
  - ข้าง ๆ ฉบับที่เปิด (`sync/nearby`): ทุกครั้งที่ฉบับที่ reader เปิดเปลี่ยน (`Nearby::moved`) ถาม disk (`Job::WithoutBodies`)
    ว่าแถวข้าง ๆ ข้างละไม่เกิน 2 แถว (ใกล้ก่อน ถัดลงก่อนถัดขึ้น: +1, −1, +2, −2 ตามแถวที่ list แสดงอยู่ รวมผลค้น) ฉบับไหนยังไม่มี
    body แล้วดึงล่วงหน้า (`Wanted::Ahead`) เฉพาะที่ไฟล์ไม่ใหญ่ (`fetches_ahead`: เกณฑ์เดียวกับเมลใหม่) — เดินไปฉบับถัดไปจึงเปิดทันที
    และเปิดได้แม้ offline; ใน Trash/Junk ก็ดึง (คนกำลังอ่านอยู่ตรงนั้น); disk ตอบไม่ได้ก็เงียบ เพราะ reader ยังดาวน์โหลดเองเมื่อแสดง
  - worker ที่หยุดเอง → เมลที่ reader รออยู่ขึ้น Failed ("Ore stopped downloading …"), ขอครั้งหน้าเริ่ม worker ใหม่
- **watch (`app/sync/watching`)** — `Servers::watch(account)` ให้ watch ที่ยังไม่ต่อจนเริ่ม (demo → `DemoWatch`, iCloud/IMAP →
  `ImapWatch` ด้วย `Credentials` เดียวกัน, Gmail ด้วย app password → `ImapWatch::all_mail`, Gmail → `GmailWatch` ของ
  `GmailAccount` เดียวกัน, ที่ Ore ยัง watch ไม่ได้ →
  `None`); `Watcher` ต่อ account ข้าง worker:
  `Off { after }` | `On(Watching)` | `Never`
  - เริ่มเมื่อ full pass ที่จบหลัง `after` ไปถึง server แล้ว (`State::synced_at() > after`) — ไม่เริ่มคู่กับ pass แรก (รหัสผิดจะได้
    ไม่ถูกปฏิเสธสองครั้ง); รันบน `rune::task::spawn` ("ore-watch"), ทุกข่าว/การจบส่งเข้า channel แล้วปลุกหน้าต่าง (`Teller`:
    channel drop ก่อน wake หน้าต่างจึงเห็นว่า watch ที่ panic หายไป)
  - ทุก poll: ข่าว → `Event::Pushed(scope)` (เมลใหม่มาทันทีโดย full pass ถัดไปยังถึงเวลาเดิม); account หยุดพักหรือ `SignedOut`
    → หยุด watch (`Off { after: None }`: ระหว่างนั้น Ore ไม่ถาม server อะไร); watch ล้ม/panic หรือถูกปล่อยเพราะ connection อาจตายแล้ว
    (`let_go`) → `Off { after: synced_at }` เริ่มใหม่หลัง full pass *ถัดไป* — server ที่ตัด watch ซ้ำ ๆ ถูกลองครั้งละ pass ไม่วน; `Unsupported` / ไม่มี watch → `Never`
  - `Watching` drop (account ถูกลบ, worker หยุด, หยุดพัก) → `WatchHandle::stop` วางสายทันที; watch ที่ถูกหยุดไม่บอกอะไรอีก (channel ปิดแล้ว);
    watch ไม่นับใน `is_settled` (มันรอเสมอ) — test ที่ต้องการข่าวรอด้วย `until(...)`, test ที่ต้องไม่มีข่าวใช้ `DemoServer::silent()`
- **ผู้ใช้มา หันไป และปิด (`app/sync/leaving`)** — `App::focus` → `attend(here)`: กลับมา → ทุก watch เป็น `Pace::CLOSE` (ถามทันที:
  สิ่งที่เพิ่งทำบนมือถือหรือหน้า Gmail เห็นที่นี่เลย) และ account ที่หยุดพักได้ `Reconnect`; หันไป → `Pace::EASY` และ `end_hold`:
  สิ่งที่เปลี่ยนและ draft ที่เขียนไปถึง server เลย เพราะผู้ใช้อาจไปดูมันที่อื่น
  - ปิด Ore (`App::close` → `finish_changes`, หลัง `finish_sending`) — `end_hold`, เริ่ม request และ upload ของทุก account แล้วรอคำตอบ
    รวมไม่เกิน `CLOSE_WAIT` (3 s) จนไม่มีอะไรค้าง (`has_unsent`) และ worker ไม่ได้ถามอะไรอยู่ (`State::is_asking`: upload ของ draft
    ที่ส่งหรือทิ้งไปแล้วทิ้งสำเนาไว้บน server ซึ่งต้องลบ); ที่ยังไม่ถูกรับอยู่ใน database และไปเมื่อเปิดครั้งหน้า
- **เทียบทั้ง account (`app/sync/surveys`)** — `Surveys` ต่อ account: `Asking(Receiver)` | `Asked { since, after }` | `Unsaid`; เมื่อ full
  pass ของ account ไปถึง server แล้ว (พัก และ `synced_at`) ถาม `Session::survey` บน worker ของมันเอง ("ore-survey", session ใหม่, งานเดียว
  แล้วจบ) ครั้งแรกหลังเปิด Ore แล้ววันละครั้ง (`EVERY`); ถามไม่ได้ → อีก 10 นาที (`SOONEST`); Get Mail (`hurry`) ถามใหม่ถ้าถามไปเกิน 10 นาที
  แล้ว. คำตอบ (`take_surveys`, รับก่อน syncing ของแต่ละ account ขยับในรอบเดียวกัน จึงอ่านใหม่ทันที) → `store.doubt_unlike`: สถานะที่ผิดอยู่ใน database แล้ว ไม่ว่าเพราะอะไร จึงหายเองโดยไม่ต้อง sync ใหม่ทั้ง account
- **เครื่องหมายใน sidebar (`features/sidebar/src/status.rs`)** — ท้าย header ของ account (`SidebarSection::action`,
  key `status_key(account)`) เฉพาะเมื่อน่ามอง: `Updated` ไม่มีอะไร; `Checking` = `Loader` จาง ๆ ที่โผล่เมื่อ pass นานถึง 1 s
  (`enter_delay(widgets::CHECK_SHOWS_AFTER)` — pass เร็ว ๆ ทุก 5 นาทีจึงไม่กระพริบ); หยุดพักเพราะออฟไลน์ = เมฆขีดฆ่า, เพราะ server ให้รอ = นาฬิกา (จาง ๆ);
  sign in ไม่ผ่าน / ไม่มี credential = กุญแจ (กดเพื่อให้รหัสใหม่ เมื่อ account มี server), ล้ม = เครื่องหมายเตือน (สี `warning`); เหตุผลและเวลาที่ลองใหม่อยู่ใน tooltip และ label

## เมลเก่า: Load Older (`message-list/older`, `app/sync/older`)

server ให้แค่เมลใหม่สุดตอนอ่านครั้งแรก (IMAP 200, demo 12); ที่เก่ากว่ามาเมื่อผู้ใช้เลื่อนไปถึง ทีละ batch

- **list (`features/message-list/src/older.rs`)** — `OlderMail`: `None` | `Waiting` | `Loading` | `Failed(ServerError)` จาก
  `MessageListHost::older_mail`; ขอเอง (`load_older(false)`) เมื่อ list ของ scope ที่เปิดใกล้ท้าย — แถวบนจอเลยแถวที่
  `len − 25` (`AHEAD` ใน `lib.rs` ร่วมกับหน้าถัดไปของการค้นบน server, ประมาณสองหน้าจอ ให้มาก่อนผู้ใช้ถึงท้าย) หรือ list ว่าง — และเมลเก่ารออยู่ (`Waiting`): ตรวจทั้งตอนแถวบนจอ
  เปลี่ยน (`on_visible_rows`) และทุก poll (`refresh` คืน true เมื่อขอ: ล้มทันทีได้) จึงอ่านต่อเองจนเลยท้ายจอพอ หรือถึงฉบับแรก;
  list จำแถวที่เห็นบนจอล่าสุด (`visible`) กับสิ่งที่มันแสดงตอนนั้น (`seen_in`) แล้ว `near_end` เทียบกับจำนวนแถว*ตอนนี้* — แถวที่มา
  ทีหลัง (pass แรกของ account ที่เติม list ที่เคยมีไม่กี่แถว) ทำให้ท้ายไกลออกไปทันทีโดยไม่ต้องรอ layout ถัดไป; scope อื่น
  (ก่อน layout แรกของ list ใหม่) และผลการค้นหาไม่ขอ
- **แถวท้าย** — virtual row ถัดจากแถวสุดท้าย (key `message-older`; growth stack ต้องเป็นลูกสุดท้ายของ scroll จึงไม่ใช่ sibling)
  ตราบที่มีเมลเก่า: `Loader` จาง ๆ ระหว่างรอ/อ่าน, ล้ม → "Couldn’t load older messages. {why}" + ปุ่ม Try Again
  (`load_older(true)`); list ว่าง: `Loader` กลางพื้นที่ หรือ empty state "Couldn’t Load Messages" + เหตุผล + Try Again แทนคำว่า
  "… is empty" (มันไม่ว่าง: เมลยังอยู่บน server); ล้มแล้วไม่ขอเองอีกจนผู้ใช้กด หรือเปลี่ยน scope
- scene: `older-mail` (Sent ของ demo account: แถวใหม่สุด + ล้มเพราะ server ไปไม่ถึง), `older-mail-empty` (Archive ที่เมลเก่ากว่า
  ที่อ่านทั้งหมด)

## ค้นบน server (`ore_core::server_search`, `message-list/servers`, `app/sync/searching`)

เมลที่ sync ยังไม่เคยนำมา (เก่ากว่าที่อ่านครั้งแรก) หาเจอได้แค่บน server: store แสดงสิ่งที่มันหาเจอเองทันที แล้วถาม server ของทุก
account ที่การค้นไปถึงข้าง ๆ กัน; hit ที่ Ore ไม่มีถูก list และเก็บไว้ตั้งแต่นั้น (ค้นครั้งหน้าเจอที่นี่เลย แม้ server ไปไม่ถึง)

- **domain (`ore_core::server_search`)** — `ServerSearch` = หน้าหนึ่งที่ขอ session ของ account: query, `SearchArea` (`AllMail`
  ไม่รวม Trash/Junk | `Anywhere` | `Mailboxes(ids)`), mailbox ของ account, cursor ของ sync ทุก scope (เมลบน server ที่เลยตรงนั้นคือ
  เมลใหม่ ของ sync ที่จะนำมา — การค้นไม่แตะ), `known` (ชื่อเมลที่ Ore มี: hit พวกนี้ฟรี ไม่ list ซ้ำ), `after` (หน้าก่อนจบที่ไหน),
  `limit` (`PAGE` = 25 hit ใหม่ต่อ part), `now` + `tz` ของวันที่ใน query
  - session ตอบทีละ part ที่ server ค้นแยกกัน (IMAP: ทีละ mailbox, demo: ทั้ง account) เป็น `SearchHits` (hit ทั้งหมดของ part
    ใหม่สุดก่อน + header ของที่ Ore ไม่มี เป็น change set ที่ไม่มี cursor: ไม่ขยับ scope ไหน และไม่ "มาถึง" — ไม่ notify) แล้วจบหน้า
    ด้วย `SearchPage` (`next`: `SearchToken` ของหน้าถัดไป, `frontier`: hit เก่าสุดของแต่ละ part ที่ยังมีอีก)
  - `Search` (state machine ของการค้นทั้งชุด, เลข `number` แยกคำตอบของการค้นก่อนหน้า) ถือ `Part` ต่อ account:
    `Reading { after, frontier }` | `More { next, frontier }` | `Done` | `Failed { why, after, frontier }`; `step(&mut Search, Event)
    -> Vec<Ask>`: `Found` (hit ที่เก็บแล้ว เรียงตามที่มา ไม่ซ้ำ) / `Ended` / `Failed` มีผลเฉพาะ part ที่กำลังอ่าน, `More { again }`
    ให้ทุก part ที่มีอีกอ่านหน้าถัดไป (`again`: ที่ล้มอ่านหน้าเดิมอีกครั้ง), `Gone(account)` ทิ้ง part นั้น
  - **frontier** — เมลที่เก่ากว่า frontier ใหม่สุดของ part ที่ยังมีอีก/กำลังอ่าน (`Search::frontier`) ยังไม่แสดง: server อาจมี hit
    ใหม่กว่านั้นที่ยังไม่มีหน้าไหนไปถึง แสดงไปก่อนหน้าถัดไปก็จะแทรกกลางแถวที่เห็นแล้ว; part ที่กำลังอ่านถือ frontier ของหน้าก่อน
    จนหน้านี้มา (ปล่อยระหว่างนั้นแถวเก่าจะโผล่แล้วหายอีก); part ที่ล้มหรือหมดแล้วไม่กั้น
- **store** — `search_area(account, query, scope)` = ที่ที่ server ของ account ค้นแบบเดียวกับที่ store ค้นเอง (`in:` ก่อน แล้ว
  scope; Flagged = All Mail + `is:flagged`; `label:`/`in:` ที่ไม่ใช่ role = mailbox Custom ของ account ที่ `search::names` ตรง
(ชื่อหรือ path, ไม่สนตัวพิมพ์, เว้นวรรค `/` `_` พิมพ์เป็น `-` แบบ Gmail); `larger:`/`smaller:` ส่งเป็น bytes
(IMAP `LARGER`/`SMALLER`, Gmail `larger:`/`smaller:`, Outlook KQL `size:a..b`); store ตัดสินเองเมื่อรู้ขนาด — hit ของ server
ที่ยังไม่รู้ขนาดผ่าน (`Matcher::admits`), เมลในเครื่องที่ไม่รู้ขนาดไม่ผ่าน (`matches`); None เมื่อ account ไม่มีที่ให้ค้น เช่น `in:sent`
ที่ไม่มี Sent บน server หรือ label ที่ไม่มี);
  query ที่ส่งมีเฉพาะสิ่งที่ server นั้นตัดสินได้ (`asked_of`): หมวดเฉพาะ server ที่จัดเมลเอง (`Provider::sorts_mail`: Gmail ทั้งสองทาง),
  importance เฉพาะ server แบบนั้นที่มี mailbox Important, ไม่ส่ง muted; hit ที่ได้มา store ตัดสินซ้ำด้วย query เต็ม (`stands`). None ด้วยเมื่อ
  ไม่มี server ไหนมีของที่ตรง (`is:muted`, `in:snoozed`, `is:important` ใน account ที่ไม่ทำเครื่องหมาย) หรือตัดแล้วไม่เหลืออะไรให้ถาม
  (`category:` ล้วนกับ IMAP/Outlook); `list:` เป็น Gmail `list:`, IMAP `HEADER LIST-ID`, Outlook ค้นไม่ได้ → `Refused`;
  `server_search(…)` ประกอบ `ServerSearch`; `take_hits(account, cursors, hits)` เก็บ header ของฉบับที่ยังไม่มี (`take_found`, ดู
  เมลที่อาจไม่ตรงกับ server; `cursors` = ที่ sync อ่านถึงตอนถาม) (change set ที่ชื่อ mailbox ไม่รู้จักถูกปฏิเสธ
  แบบ sync) คืน id ตามลำดับที่ server ให้; `search_frontier` = เวลาของ hit ใหม่สุดใน frontier ของหน้า;
  `search(…, ServerHits { hits, frontier })` รวม hit ของ server ที่ยังอยู่ในที่ที่ค้นและผ่านสิ่งที่ store ตัดสินเองได้
  (`Matcher::admits`: ยังไม่อ่าน, flag, ไฟล์, วันที่ — คำเป็นเรื่องของ server) กับผลของมันเอง ไม่เอาที่เก่ากว่า frontier
- **`Session::search(search, found)`** — หน้าหนึ่ง ใหม่สุดก่อน ไม่เปลี่ยนอะไรบน server; query ที่ server ค้นไม่ได้ → `Refused`
  - IMAP: ดู Session IMAP › ค้น; demo: `DemoServer` ค้นเองแบบง่าย ๆ (ไม่ใช้ matcher ของ Ore — แบบที่ server จริงมีของมันเอง):
    คำอยู่ใน header หรือคำของ body (ไม่สนตัวพิมพ์), ไม่รวม Trash/Junk เว้นแต่ `Anywhere`, หน้าละ `limit` hit ใหม่ ใหม่สุดก่อน,
    token = hit สุดท้ายที่หน้าครอบ `<วินาที> <ชื่อ>`; เมลที่เปลี่ยนหลัง version ที่ sync อ่านถึงซึ่ง Ore ไม่มีปล่อยให้ sync;
    token อ่านไม่ออก → `Garbled`
- **app (`app/sync/searching`)** — `Searching`: การค้นปัจจุบัน + worker ค้นต่อ account (`Searcher`: session ของมันเอง จาก
  `Servers::session` ตัวที่สาม, `stream("ore-search", …)` ส่งทุก part ทันทีที่อ่านได้ แล้วปลุกหน้าต่าง)
  - `search_servers(Some((query, scope)))` → `Search::start` กับ account ที่ Ore sync อยู่ซึ่ง `search_area` ไม่ใช่ None แล้วขอหน้าแรก;
    `None` ทิ้งการค้น; `more_results(again)` → `Event::More`
  - ขอแต่ละหน้า (`ask_page`): account รอ sign in → ล้มทันทีด้วยเหตุผลนั้น (ไม่ส่งรหัสที่ server ปฏิเสธซ้ำ), ไม่มีที่ให้ค้นแล้ว →
    `Gone`, worker ส่งไม่ถึง → ทิ้ง worker แล้วล้ม (ขอครั้งหน้าเริ่มใหม่)
  - ทุก poll (`take_search_answers`): part → `take_hits` → `Found` (คำตอบของการค้นก่อนหน้าก็เก็บ แต่ไม่ขยับการค้นไหน);
    จบหน้า → `Ended` พร้อม frontier จาก `search_frontier`; account ที่ถูกลบ → `Gone`; ไม่นับว่า idle จนไม่มีหน้าค้างอยู่
- **list (`features/message-list/src/servers.rs`)** — `MessageListHost::{can_search_servers, server_search, search_servers,
  more_results}`; การค้นของ server เป็นของผลที่แสดงอยู่เมื่อ `is_for(query, area)` เท่านั้น
  - **ถามเมื่อไร** — พิมพ์: รอให้หยุดพิมพ์ 0.8 s (`PAUSE`, `servers_due` บนนาฬิกาของหน้าต่าง, app ปลุกด้วย `SEARCH_DUE` ที่
    `next_due`) เฉพาะเมื่อมี server ให้ถามและคำค้นเจาะจงพอ (`is_specific_enough_for_server`: คำยาว ≥ 3 ตัว หรือ filter ล้วน);
    Return / `search_for` / ปุ่ม "Search on Server" ถามทันที (ถามแล้วและมีที่ล้ม → ขอที่ล้มอีกครั้ง); เปลี่ยน "Search in" ถามใหม่
    ทันที; ล้างช่อง / จบการค้น → `search_servers(None)`
  - **หน้าถัดไป** — มาเอง (`more_results(false)`) เมื่อผลค้นใกล้ท้ายแบบ Load Older (`near_end`, `AHEAD` ร่วมกัน), server มีอีก,
    ไม่มีที่กำลังอ่าน และไม่มีที่ล้ม
  - **แถวท้าย** (key `message-search-servers`) — spinner + "Searching {A, B and C}…" ระหว่างอ่าน, "Loading more results"
    ระหว่างที่หน้าถัดไปจะมาเอง, ล้ม → เหตุผลต่อ account + ปุ่ม "More Results" (มีอีกด้วย) หรือ "Try Again" (key
    `message-search-again`), ไม่มี account ไหนมีที่ให้ค้น → บอกว่าแสดงแค่เมลในเครื่อง; ยังไม่ได้ถามและไม่มีอะไรรอ → ปุ่ม
    "Search on Server" (key `message-search-on-server`)
  - **ว่าง** — "Searching…" ระหว่างรอถามหรือ server ยังให้ต่อได้; แล้ว "No Results" พร้อมเหตุผลของที่ล้ม/ไม่มีที่ค้น และปุ่มเดียวกัน
  - ข้อความ: ไปไม่ถึง → "Couldn’t reach {name}. Showing mail on this computer."; ให้ช้าลง → "{name} asked Ore to slow down. Try
    again in a minute."; sign in → "Sign in to {name} again to search its server."; ปฏิเสธ → "{name} can’t search for this on its
    server. {why}"; อ่านไม่ออก → "Couldn’t search {name}: {why}"
- scene: `server-search` (ค้น "ledger" ใน demo account: hit เก่าที่มีแค่บน server), `server-search-failed` (server ไปไม่ถึง)

## conversation ที่เหลือจาก server (`ore_core::thread_search`, `app/sync/threads`)

sync อ่านแต่ละ mailbox ย้อนไปแค่ช่วงหนึ่ง conversation จึงอาจขาดฉบับเก่า หรือคำตอบที่ file ไว้ในที่ที่ sync ยังอ่านไม่ถึง
(Sent, Archive): เปิดมัน หรือทำอะไรที่ต้องไปถึงทุกฉบับของมัน เมื่อไร ถาม server ของ account ครั้งเดียวว่ามีอะไรของ conversation
นั้นอีก แล้วเก็บแบบ hit ของการค้น และทำสิ่งที่ผู้ใช้ทำไปแล้วกับฉบับที่ได้มาด้วย

- **domain (`ore_core::thread_search`)** — `ThreadSearch { hint, message_ids, mailboxes, cursors, known }`: id ที่ server ให้กับ
  conversation (`threadId` ของ Gmail, `conversationId` ของ Outlook) ถ้ามี, Message-ID ทุกอันที่ conversation เอ่ยถึง (References,
  In-Reply-To, Message-ID; ฉบับเก่าก่อน ไม่ซ้ำ), mailbox ของ account, cursor ของ sync ทุก scope, ชื่อเมลที่ Ore มี;
  `related(headers, ids)` = เฉพาะ header ที่ Message-ID, In-Reply-To หรือ References ตรงกับ id ของ conversation ทั้งตัว (server ที่ค้น
  header field หา text ข้างใน จึงเจอเมลที่แค่อ้าง id ในข้อความได้)
- **store** — `thread_search(message)` → `(account, thread, ThreadSearch)` หรือ None เมื่อไม่มีอะไรให้ถาม: เมลไม่อยู่, server ของ
  account ไม่มีเมลเก่ากว่าที่ sync อ่านนอก Trash/Junk (`older_mail(AllMail)`), หรือ conversation ไม่มีอะไรให้หา; `take_thread(account,
  cursors, found)` เก็บแต่ละ change set แบบ `take_hits` (ชื่อ mailbox ที่ server ไม่ list → ปฏิเสธทั้งชุด) คืนเมลที่ใหม่ต่อ Ore
- **`Session::search_thread(thread)`** — change set ที่ไม่มี cursor (ไม่ขยับ scope ไหน และไม่มีเมลไหน "มาถึง"), ไม่ดูใน Trash/Junk,
  ไม่เปลี่ยนอะไรบน server; เมลที่ sync ยังไม่อ่าน (เมลใหม่) ปล่อยให้ sync; IMAP ให้ชุดละ mailbox ที่เหลือให้ทั้ง account ชุดเดียว
  - IMAP (`threads`): ไม่มี id ของ conversation จึงหาด้วย Message-ID ของฉบับแรกกับสามฉบับท้าย (`SEARCHED_IDS` = 4) ใน
    Message-ID / In-Reply-To / References (`UID SEARCH` ด้วย `HEADER` ซ้อน OR ทางขวา); ทีละ mailbox ที่ sync อ่าน (เลือกใหม่,
    UIDVALIDITY ต้องตรงกับ cursor) เอาเฉพาะ UID ต่ำกว่าที่ sync อ่านถึงซึ่ง Ore ไม่มี ใหม่สุดไม่เกิน 50 (`MOST`) แล้ว list และกรองด้วย
    `related`; mailbox ที่ server ไม่ยอมค้นข้ามไป เว้นแต่ไม่ยอมเลยสักที่
  - Gmail (`threads`): `GET /threads/{hint}` (`format=full`, เฉพาะ field ของ header) — thread ไม่มีแล้ว (404) → ว่าง; ข้าม
    Spam/Trash และที่ Ore มี (เมลใหม่กว่าที่ sync อ่านถึงก็เอา: sync บอกทีหลังว่ามันมา); ไม่มี hint หรือ cursor ที่ session นี้ไม่ได้เขียน → ไม่ถาม
  - Graph (`threads`): `/me/messages?$filter=conversationId eq '<hint>'` (`$top=100`, ไม่มี `$orderby`: Graph ไม่ยอมเรียงคู่กับ
    filter นี้) ตามหน้า `@odata.nextLink`; ข้าม folder ที่ไม่แสดง, Junk/Deleted Items, ที่ Ore มี และเมลใหม่ (`reading::is_new`,
    กฎเดียวกับการค้น); ทั้งการค้นและ conversation ให้ change set ต่อ folder (`reading::by_folder`): sync ของ Outlook อ่านทีละ folder
    เมลที่เจอจึงต้องอยู่ใน scope ที่ sync จะอ่านต่อจริง (`Doubt::Beside`)
  - demo: เมลที่ Ore ไม่มี, ไม่ใช่เมลใหม่, อยู่นอก Trash/Junk ซึ่ง `related` กับ conversation, เก่าก่อน
- **app (`app/sync/threads`)** — `Threads { around, lookups, turns, paced, last, brought }`: แต่ละ conversation มี `Lookup` ของตัวเอง
  ขยับด้วย `step(&mut Lookup, Event)`: `Unasked` | `Waiting(ask, turn)` | `Asking(ask)` | `Failed(ask, at)` | `Answered`.
  ทุก poll (`App::look_up_threads`) ส่งอันถัดไปของแต่ละ account: `thread_search` → `Job::Thread` ให้ worker ค้นของ account
  (`Searching::hand`, worker เดียวกับหน้าของการค้นบน server: `Job` = `Page` | `Thread`, `Answer` = `Page` | `Thread`, `working`
  นับทั้งสองแบบ); ไม่ถาม account ที่ Ore ไม่ sync หรือที่รอ sign in ใหม่ (server จะปฏิเสธรหัสเดิมอีก): มันรออยู่ใน `Waiting`
  - **ถามเมื่อไร** — ฉบับที่เปิดเปลี่ยน (`moved`) หรือทำกับแถวสิ่งที่ `Action::needs_every_message` (archive, trash, junk, ย้าย,
    snooze, mute, อ่านแล้ว, เอาธงหรือ important ออก) และ account นั้นยังมีเมลเก่ากว่าที่อ่าน (`older_mail`)
  - **ทีละอันต่อ account** — ที่เปิดล่าสุดก่อน (`Turn::Opened`) แล้วที่ทำไว้ตามลำดับ (`Turn::ActedOn`) ซึ่งเว้นจากที่
    ถามครั้งก่อนอย่างน้อย `APART` (5 วินาทีตามนาฬิกาของหน้าต่าง, `LOOKUP_DUE` ปลุก): archive ทีละร้อยแถวจึงไม่ถล่ม server และไม่
    กินโควตาต่อนาทีของ account (`threads.get` ของ Gmail แพงสุด) ไปจาก sync และสิ่งที่ผู้ใช้ทำ
  - **จำสิ่งที่ทำ** — `Ask::done`: ทุกอย่างที่ทำกับทั้ง conversation ก่อนคำตอบมา (การเปิดคือ `MarkRead(true)`) พร้อม `ChangeId` และ
    `ore_core::Seen` (`MailStore::seen_of`: เวลาที่ทำ, เวลาของฉบับใหม่สุด*จากคนอื่น*ที่อยู่ที่นี่ตอนนั้น, Message-ID ของฉบับที่อยู่ที่นี่). เมลของ conversation มาได้หลายทางก่อนถึงตาถาม
    (Load Older, history, การค้น, survey) จึงไม่ผูกกับคำตอบ: `Threads::follow_mail` ดูทุกฉบับที่เข้า store หลังจากดูครั้งก่อน
    (`last_in` / `came_after`) หลังทุก poll ของ sync และก่อนคำตอบปิด lookup → `App::finish_threads` ทำซ้ำตามลำดับกับฉบับพวกนั้น
    (`MailStore::reach_brought`) เฉพาะที่ผู้ใช้ทำกับมันจริง: ฉบับที่มาหลังทำ หรือมาก่อนแต่ใหม่กว่าทุกฉบับจากคนอื่นที่เห็นและยังไม่อ่าน
    (reply ที่กำลังเดินทางมา) ยังเป็นเมลใหม่ของผู้ใช้ ไม่โดน archive หรืออ่านโดยไม่เคยเห็น; ฉบับที่ Message-ID เคยอยู่ที่นี่แล้วคือฉบับที่ถูกย้าย
    บนเครื่องอื่นหลังจากนั้น (IMAP ตั้งชื่อใหม่ทุกครั้งที่ย้าย) จึงอยู่ที่ผู้ใช้ย้ายไป; ฉบับที่มาอยู่ใน Trash/Junk แล้วไปอยู่ที่นั่นด้วยเรื่องของมันเอง; Move to Inbox
    ล้างการ file ก่อนหน้า (`Done::standing`): ฉบับที่ยังไม่เคยถูก file อยู่ที่เดิม. conversation ที่เมลใหม่รวมเข้าด้วยกันเก็บ lookup ของตัวเอง
    (`by_conversation`) สิ่งที่ทำหลังจากนั้นลงทุกอัน; ฉบับที่ใช้ถามหายไป → ถามด้วยฉบับอื่นของ conversation (`found_by`). แล้วรวม `Undo` เข้ากับการเปลี่ยนเดิม (`History::join`) — ⌘Z ครั้งเดียวคืนทั้งหมด; undo ก่อนคำตอบมา → ลืมมัน
    (`Event::Undone`) และเลิกถามถ้าไม่เหลืออะไรให้ทำ. ไม่เก็บข้ามการเปิด Ore
  - ตอบสำเร็จ → `take_thread` แล้ว `Answered` ทั้ง conversation ที่ถามและ conversation ที่ฉบับนั้นอยู่ตอนนี้ (เมลที่มาอาจรวมมันเข้ากับ
    conversation อื่น; อันที่รอถามของตัวเองอยู่ยังรอต่อ); ล้ม (หรือเก็บไม่ได้, worker หยุด) → ไม่มีอะไรค้างให้ทำก็ลืม เปิดครั้งหน้าถามใหม่ มีก็ `Failed`: ถามใหม่เมื่อ sync
    ถึง server อีกครั้งหลังจากนั้น (`synced_at`) ไม่เกิน `TRIES` (3) ครั้ง หรือทันทีที่เปิดมัน ระหว่างนั้นอันที่ทำไว้อื่น ๆ ของ account รอด้วย;
    reader แสดงสิ่งที่ Ore มีเงียบ ๆ (ไม่มีใครรอ); account ถูกลบ → `follow` ลืม
  - change set ของคำตอบเข้า store บน UI thread ตามลำดับเดียวกับของ sync; สิ่งที่เปลี่ยนระหว่างคำตอบเดินทางกับ pass ที่กำลังอ่าน
    เป็นเรื่องของ `Doubt::Beside`

## เมลใหม่ (`ore_core::new_mail`, `app/notify`, `settings/notifications`)

เมลใหม่คือเมลที่*มาถึง* (`Applied::arrived`) แล้วรออยู่ใน Inbox: กฎอยู่ใน domain ส่วน app แค่ post, ให้ปุ่ม และเก็บคืน

- **กฎ (`ore_core::new_mail`)** — `announce(store, account, arrived, now, Rule, &mut Told) -> Option<Announcement>`
  - นับเมื่อ: ยังไม่อ่านและไม่ใช่ draft; อยู่ใน mailbox ที่ role เป็น Inbox และไม่อยู่ใน Junk/Trash/Sent/Drafts; ไม่ได้มาจาก
    ที่อยู่ของเจ้าของ (`Account::owns`); ไม่เก่ากว่า `RECENT` (3 วัน; วันในอนาคตนับเป็นตอนนี้) — เมลเก่าที่ server เพิ่งให้มา
    จึงไม่ท่วม notifications
  - บอกอันไหน (`Rule { notify, tabs }`): `Notify::Off` ไม่บอกเลย; `Primary` (ค่าเริ่ม แบบ Gmail) เฉพาะเมลที่ `tab_of` เป็น
    Primary — หมวดที่ไม่มีแท็บและ inbox ที่ไม่มีแท็บเลยนับเป็น Primary, ผู้ส่งที่จัดเองนับตามที่จัด; `All` ทุกแท็บ. เมลที่ไม่บอก
    admit ใน ledger เหมือนกัน (เปลี่ยนใจทีหลังก็ไม่ถูกบอกย้อน) และไม่นับใน `BURST` หรือ `Summary`
  - `Told` (ledger) บอกแต่ละฉบับครั้งเดียว: key คือ Message-ID ที่ normalize (ตัด `<>` และช่องว่าง, ตัวพิมพ์เล็ก) หรือ id ของ
    ที่นี่, จำ 1000 ฉบับล่าสุด — สำเนาเดียวกันในหลาย mailbox บอกครั้งเดียว; admit แม้ notifications ปิดหรือหน้าต่างอยู่หน้าสุด
    เมลจึงไม่ถูกบอกทีหลัง
  - เรียงเก่าก่อน; เกิน `BURST` (5) → `Summary` (นับทั้งหมด, 50 ฉบับใหม่สุด, ผู้ส่งต่างกันไม่เกิน 3 ใหม่สุดก่อน + จำนวนผู้ส่ง)
  - `Posted` จำ notification ที่แสดงอยู่ (`Notice::Message(id)` | `Notice::Summary(account)`, 200 อัน) กับเมลที่แต่ละอันบอก;
    `out_of_date(store)` = อันที่ไม่มีเมลไหนรอใน Inbox แล้ว (`waits_in_inbox`) — อ่าน ย้าย ทิ้ง ลบ ที่นี่หรือเครื่องอื่นเหมือนกัน
- **เมลมาถึงเมื่อไร** — ตาม `caught_up` (สิ่งที่ server มี): อ่านครั้งแรก, reset และ read-back ไม่มีเมลมาถึง; `Line` (app/sync)
  เก็บ `Turn::arrived` แยกจาก `inserted` (ดึงล่วงหน้า) แล้วส่ง (`Polled::arrived`) เมื่อ pass จบไม่ว่าจบแบบไหน — เมลอยู่ที่นี่แล้ว,
  และเมลหลายฉบับใน pass เดียวรวมเป็น summary ได้
- **app (`app/notify`)** — `Notifications` บน UI thread; `Notifier` (trait) บน worker ของมันเอง ("ore-notify"; บน Linux call
  แรกต่อ D-Bus นานได้ถึง ~2.5 s)
  - `SystemNotifier` = rune-notify (`register` identity ใน `run()` ก่อนเปิดหน้าต่าง ยกเว้น headless); `MemoryNotifier` (demo,
    scene, test) จำสิ่งที่ถูกขอ (`Asked`) และตอบแบบระบบ — ถูกถามแล้วอนุญาต; test รอ worker ด้วย `take_asked_once` (`Condvar`)
  - job: `Read` | `Ask` | `Post` | `Remove`; คำตอบ permission และ click (จาก thread ไหนก็ได้) เข้า channel แล้วปลุกหน้าต่าง
    (`Teller`); `bring_to_front` บน UI thread
  - ชื่อ: `mail.<id>` (บอกซ้ำแทนอันเดิม), `summary.<account>` (burst ใหม่แทนอันเก่าของ account); เมล: title = ผู้ส่ง, body =
    หัวเรื่อง (`display_subject`) + preview, เสียง, ปุ่ม Mark as Read / Archive / Move to Trash / Reply; summary: "N New
    Messages", ชื่อ account + "Ana, Ben and Cat" / "Ana, Ben, Cat and 2 more", ไม่มีปุ่ม (ปุ่มเป็นของเมลฉบับเดียว)
  - post เมื่อ `Rule` บอกเมลนั้น (`notify_new_mail` + `inbox_tabs`), ระบบอนุญาต (ตามที่ได้ยินล่าสุด) และหน้าต่างไม่ได้ focus (`on_focus`: list แสดงอยู่แล้ว
    และไอคอนนับ); ไม่งั้นแค่ admit ใน ledger
  - เมลใหม่และ alert ผ่าน `show(Telling)` (notification ที่จะแสดงพร้อมกัน + `Announcement` ของเมล, alert ไม่มี): อนุญาต →
    post (+ `Posted`); คำตอบล่าสุดคือ `Denied` → `Refused` อ่าน permission ใหม่แล้วพักไว้ใน `held` — คนอาจเปิดคืนใน settings
    ของระบบตอน Ore อยู่ข้างหลัง ซึ่งไม่มี `Returned`; คำตอบถัดไป (`release`) post ที่พักไว้ถ้าตอนนี้อนุญาต ไม่งั้นทิ้ง (ไม่บอก
    ทีหลัง); ขณะ `Asking`/ยังไม่รู้/`Unavailable` → ทิ้งเหมือนเดิม
  - consent (`notify/consent`): `Reading` → `Known(p)`; `Wanted` ขณะ `Known(NotDetermined)` → `Asking` → `Answered(p)` — ถาม
    คนเฉพาะเมื่อ notifications เปิดและมี account ที่ sync ถึง server แล้ว (`Syncs::has_synced`), ไม่เกินครั้งละ run แม้ระบบยัง
    ตอบว่าไม่เคยถาม; กลับมาหน้าสุด (`Returned`) อ่านใหม่โดยถือคำตอบเดิมไว้ระหว่างรอ; `Refused` ขณะ `Known(Denied)` /
    `Answered(Denied)` → `Read` (สถานะไม่เปลี่ยน), อย่างอื่นไม่ทำอะไร; `is_settled` รอคำตอบแรก
  - ใน `poll`: `hear_notifications` (คำตอบ + click; สิ่งที่ click ขอ server ไปใน pass นี้) → `poll_sync` บอกเมลที่มาถึง
    (`tell_new_mail`) → `follow_notifications` (ขออนุญาตเมื่อถึงเวลา, เก็บคืนเมื่อ `store.revision()` เปลี่ยน); permission ที่
    เปลี่ยนนับเป็นสิ่งที่หน้าต่างแสดงเปลี่ยน (Settings)
  - click: เมล → ปิด Settings, เปิดเมลที่ list แสดงอยู่ ไม่งั้นใน All Inboxes (ยังรอใน Inbox) หรือ mailbox ที่มัน file แล้ว
    `bring_to_front`; summary → Inbox ของ account นั้น (All Inboxes ถ้าไม่มี); Mark as Read / Archive / Move to Trash ทำที่ Ore
    อยู่กับทั้ง conversation แบบเดียวกับแถวของมัน (`perform_on_rows`; undo ได้, ไม่ดึงหน้าต่างขึ้นมา); Reply → เปิดเมล + composer + `bring_to_front`; เมลที่หายไปแล้ว → ไม่ทำอะไร
- **Settings › General › Notifications (`settings/notifications`)** — Notify about new mail เลือก Off / Primary / All
  (`Choice::NotifyNewMail(Notify)`, เก็บเป็น `notifications.new-mail` = `Notify::name`; bool ของ Ore รุ่นก่อนอ่านเป็น Primary
  หรือ Off); ขณะไม่ใช่ Off: ระบบปิดของ Ore (`NotificationAccess::Denied`) → แถวเตือน + Open System
  Settings (Mac: `x-apple.systempreferences:…Notifications-Settings.extension?id=<APP_ID>`) / Open Settings (Windows:
  `ms-settings:notifications`), Linux ไม่มีหน้าให้เปิด; ระบบแสดงของ Ore ไม่ได้ (`Unavailable`) → เหตุผลของ platform (Mac นอก
  .app, Windows ไม่รับ registration, Linux ไม่มี notification service); `NotDetermined` นับเป็น Allowed (Ore ถามเมื่อมีเมลให้บอก)

## แจ้งเตือนก่อน event (`ore_calendar::alert`, `app/alerts`)

reminder แบบ pop-up ของปฏิทินที่แสดงอยู่ ถูกบอกใน notifications ของระบบตอนนาฬิกาเดินผ่าน ขณะ Ore เปิดอยู่ (ไม่ตั้งเวลาล่วงหน้า
กับระบบ — rune-notify post ได้อย่างเดียว); reminder ที่ถึงเวลาตอน Ore ปิดไม่ถูกบอกทีหลัง (อุปกรณ์อื่นของปฏิทินบอกไปแล้ว)

- **กฎ (`ore_calendar::alert`)**
  - `CalendarStore::reminders(window, zone)` = reminder ที่ถึงเวลาใน `window` (อ่าน occurrence เลยปลาย window ไป
    `LONGEST_LEAD` = 4 สัปดาห์), เร็วสุดก่อน; ของ event เองหรือ default ของปฏิทิน, แบบ pop-up เท่านั้น, lead ซ้ำนับครั้งเดียว
  - ไม่เตือน: ปฏิทินที่ไม่แสดง, event ที่ยกเลิกหรือ decline, คำเชิญที่ยังไม่ตอบเมื่อ account ตั้งให้เตือนเฉพาะที่ตอบแล้ว;
    `alerting(id)` = occurrence ที่ยังเตือนอยู่ (ใช้กับ Snooze และการเก็บคืน)
  - `look(reminders, now, zone) -> Look { due, next }`: `due` = ที่ถึงเวลาก่อน `now` (นับตั้งแต่ look ก่อน), occurrence ละอัน
    (อันที่ถึงเวลาล่าสุด ใกล้เวลาเริ่มที่สุด) และไม่เอา occurrence ที่จบแล้ว — look ที่มาช้าหลังเครื่องหลับจึงไม่ท่วม; `next` =
    reminder ถัดไป
  - `lead(occurrence, now, zone) -> Lead`: `Minutes(n)` (ปัดเป็นนาทีใกล้สุด, ติดลบเมื่อเริ่มแล้ว) | `Days(n)` (all-day: วันถึงวันแรก)
    — คำนวณตอนที่แสดง ไม่ใช่จาก lead ของ reminder: alert ที่มาช้าหรือ Snooze จึงบอกถูก
- **app (`app/alerts`)** — `Alerts { following, snoozed, posted }`
  - `Following`: `Off` | `On { since, due, revision }` — `follow(store, on, now, zone) -> Followed { post, take_back, next }`
    ดูปฏิทินเมื่อถึง `due` หรือ `store.revision()` เปลี่ยน: บอก reminder ใน `[since, now)`, หา `next` ภายใน `AHEAD` (1 ชม. —
    ดูซ้ำทุกชั่วโมงอยู่ดีเผื่อนาฬิกาหรือ zone ถูกตั้ง); เปิดครั้งแรกบอกตั้งแต่ตอนนั้น; ปิด → ลืมทุกอย่าง (`Off`)
  - Snooze: `snooze(id, now)` → แสดงอีกครั้งใน `SNOOZE` (5 นาที) ถ้า occurrence ยังเตือนอยู่และยังไม่จบ; ชื่อเดิมจึงแทนอันแรก
  - เก็บคืน: alert ที่แสดงอยู่ของ occurrence ที่ยังไม่เริ่ม แต่หาย/decline/ปฏิทินถูกซ่อน หรือย้ายเวลา → `Remove`; ที่เริ่มแล้วอยู่ต่อ
  - เนื้อหา (`alerts/content`): ชื่อ `event.<calendar>.<instance key | ->.<event id>` (`alert_of` อ่านกลับ); title = ชื่อ event
    ("(No title)" ถ้าว่าง), body = `when::range` ของปฏิทิน + " · " + "Starting now" / "In 10 minutes" / "In 1 hour 30 minutes" /
    "Started 5 minutes ago" / "Today" / "Tomorrow" / "In 3 days" แล้วสถานที่บรรทัดถัดไป; เสียง; ปุ่ม Join (เมื่อมี video link)
    และ Snooze 5 Minutes
  - ใน `poll`: `poll_alerts` หลัง `poll_calendar` → `Notifications::alert` (post เมื่อระบบอนุญาต แม้หน้าต่าง focus อยู่ — event
    เริ่มอยู่ดี), `remove`, `wake_at_key(ALERT_DUE)` ที่ `next`; ขออนุญาต (`want`) เมื่อเปิดแจ้งเตือนและมีปฏิทินที่แสดง
  - click (`answer_click` ส่ง `event.*` ให้ `answer_alert`): ตัว alert → ปิด Settings, ไปครึ่ง Calendar,
    `ore_feature_calendar::reveal_event` (ทางเดียวกับกดผลค้น: จบการค้น, เก็บ view ที่เปลี่ยนไป, event ที่หายแล้วไม่เปลี่ยนอะไร)
    event ในวันของมันพร้อมรายละเอียดและอยู่ในจอ, `bring_to_front`; Join → `App::open_link` ของ video link โดย Ore อยู่ที่เดิม (พังบอกใน notice); Snooze → `snooze`
- **Settings › General › Notifications** — สวิตช์ Alert before events (`Choice::EventAlerts`, เก็บเป็น
  `notifications.event-alerts`, ค่าเริ่มเปิด) ใต้ Notify about new mail; แถวเตือนเมื่อระบบปิดของ Ore แสดงเมื่อเปิดอันใดอันหนึ่ง
  และบอกว่าเปิดเพื่ออะไร ("to be told of new mail and alerted before events")

## คุยกับ mail server (`ore_net::stream`, `ore-imap`, `ore-smtp`)

ทุกอย่างในชั้นนี้ block และรันบน worker ของ account เท่านั้น; ไม่รู้เรื่องเมลของ Ore — session ใน `ore-sync` เป็นคนแปล

- **`ore_net::stream`** — `connect(host, port)` ลองทุก address (connect ไม่เกิน 15 s, อ่าน/เขียนไม่เกิน 60 s ต่อครั้ง);
  `Plain` (ก่อน STARTTLS) → `secure()` จับมือ TLS ทันที (ทุกขั้นรอเท่าการอ่าน: server ที่หยุดกลางทางหรือเงียบไปถูกปล่อยเป็น
  Unreachable พร้อมประโยคจาก `broke`), `connect_secure` (TLS ตั้งแต่ byte แรก); TLS เป็น rustls (aws-lc-rs,
  TLS 1.2+) ตรวจ cert แบบเดียวกับ browser ของ OS (platform verifier); ไม่มี connection ที่ไม่เข้ารหัสไปถึงการ sign in
  เพราะ `Private` (marker trait) มีแค่ `Secure`; `ConnectError`: Unreachable (ไปไม่ถึง/หลุด) | Untrusted (ทำให้เป็นส่วนตัวไม่ได้:
  cert ผิด, server ไม่พูด TLS) — คนละเรื่องกันสำหรับผู้ใช้; `Wait` ให้ protocol รอนานกว่า 60 s โดยตั้งใจ (IDLE, คำตอบของ
  SMTP หลังข้อความทั้งฉบับ), `broke` คือประโยคที่บอกว่า connection หลุดหรือเงียบเพราะอะไร; `Hang::hang_up_handle()` →
  `HangUp` ที่ส่งไป thread อื่นได้: `hang_up()` ปิด connection ทั้งสองทาง (`shutdown`) — การรอบน connection นั้นจบทันที
- **`ore-imap`** — `Client<S: Read + Write>` ส่งทีละ command ด้วย tag ของมัน แล้วอ่านจนได้ผล เก็บ untagged data ที่มาระหว่างทาง;
  test ใช้ connection ที่ server พูดตาม script (`testing::Wire`) ไม่ออกเน็ต
  - **อ่าน** (`reader`) — ทีละ response ทั้งก้อน: บรรทัด + literal ทุกตัวที่บรรทัดประกาศ (`{n}`) ก่อน parse จึงไม่มีวันรอ
    connection กลาง parse; บรรทัดไม่เกิน 8 MiB, literal ไม่เกิน 256 MiB (เกิน = `TooLarge` ก่อนอ่าน)
  - **parse** (`parse::Cursor`, `response`) — `Response`: Continue | Tagged | Untagged(`Data`); `Code` ที่ Ore ใช้มี type
    (UIDVALIDITY, HIGHESTMODSEQ, APPENDUID, COPYUID …, RFC 5530 → `SignInRefused`/`Unavailable`/`NonExistent`/`OverQuota`);
    ที่ไม่รู้จักข้ามทั้งก้อน (list ซ้อนไม่เกิน 32 ชั้น, ค่าใน list ติดกันได้ไม่ต้องมีช่องว่าง: address ใน envelope และ part ของ
    multipart เขียนแบบนั้น); ชื่อ mailbox เก็บเป็น bytes ตามที่ server เขียน (ใช้ส่งกลับ),
    `decode_name` (modified UTF-7) ไว้แสดงเท่านั้น; BODYSTRUCTURE → `Structure` (`structure`: Multipart | Single — ชนิด,
    parameter ที่ยัง encode อยู่, Content-ID, transfer encoding, ขนาด, `Disposition`; ซ้อนไม่เกิน 24 ชั้น, ข้ามโครงของเมลที่แนบมา
    และ extension data, ทนช่องว่างระหว่าง part และ encoding เป็น NIL); โครงที่อ่านไม่ออก = `FetchItem::Unreadable` และ response
    นั้นจบตรงนั้น (`Fetch::is_cut_short`: ไม่รู้ว่าโครงจบตรงไหน) — เสียแค่เมลฉบับนั้น ไม่ใช่ connection เพราะ response ถูกอ่านมาทั้งก้อนแล้ว
  - **ส่ง** (`command`) — argument ของ Ore เองส่งตามนั้น, string quote ได้ก็ quote ไม่งั้นเป็น literal; literal รอ server พร้อม
    (`+`) เว้นแต่ server รับเลย (LITERAL+, หรือ LITERAL- ไม่เกิน 4 KiB); server ปฏิเสธก่อน literal → ไม่ส่งต่อ (ข้อความไม่ไปเปล่า ๆ)
  - **ปลอดภัย** — greeting PREAUTH ไม่รับ (วิธีลอก STARTTLS); STARTTLS แล้วยังมี byte ค้างใน buffer = ผิด (ใครก็แทรกได้ก่อน
    เข้ารหัส); `sign_in` มีแค่บน `S: Private` (AUTHENTICATE PLAIN, SASL-IR ถ้ามี, ไม่งั้น LOGIN; LOGINDISABLED → Unsupported);
    `Command` ไม่มี `Debug` เพราะอาจมี password; capability ทิ้งแล้วถามใหม่หลัง STARTTLS และหลัง sign in (เว้นแต่ server บอกมา)
  - **UID** — `UidSet` เป็น range ขึ้นเสมอ; "ตั้งแต่ n" เขียน `n:4294967295` ไม่ใช่ `n:*` (ที่ได้เมลใหม่สุดแม้เก่ากว่า n);
    ชุดที่ยาวถูกแบ่งที่เดียว (`UidSet::per_command`: ไม่เกิน 300 range ต่อ command ให้บรรทัดไม่เกิน 8 KB ที่ทุก server อ่าน — RFC 7162
    §4) ทุก command ที่เอ่ยถึง UID; `uid_fetch` เก็บเฉพาะ UID ที่ขอ (ข่าวของเมลอื่นที่มาระหว่างทางข้ามไป) และรวม FETCH หลายก้อนของเมลเดียว;
    `uid_move` = MOVE หรือ COPY → `\Deleted` → UID EXPUNGE (ไม่มี UIDPLUS → EXPUNGE ทั้ง mailbox อย่าง client อื่น) คืน `Moved`
    ทุกก้อนที่ server บอก
  - **IDLE** (`client/idle`, RFC 2177) — `idle(renew)`: ไม่มี IDLE ใน capability → Unsupported; รอ `+` แล้วรอ untagged data
    ใด ๆ หรือความเงียบ `renew` (ดูด้วย `fill_buf` ใต้ read timeout ก่อนกิน byte ไหน จึงไม่ตัด response กลางทาง) → `DONE` → tagged
    OK; คืน data ที่ได้ยิน (capability ที่มาระหว่างทางเรียนรู้ด้วย); server จบ IDLE เองก็รับ; BYE ระหว่างรอ → Closed พร้อมเหตุผล
    ทันที (server ปล่อยแล้ว ไม่ส่ง DONE); `list_matching(pattern)`, `examine` (SELECT แบบดูอย่างเดียว)
  - **Gmail (X-GM-EXT-1)** — FETCH `X-GM-LABELS` (list ของ astring: label ของ Gmail เองเป็น atom เช่น `\Inbox` `\Important`
    `\Sent` `\Draft` `\Trash` `\Spam` `\Starred`, ของผู้ใช้เป็นชื่อ folder ตามที่ server เขียน), `X-GM-THRID`, `X-GM-MSGID` →
    `Fetch::gmail_labels/gmail_thread/gmail_message`; `uid_store_labels(set, ±, labels)` = `UID STORE ±X-GM-LABELS.SILENT (…)`
    (label ของ Gmail เองส่งเป็น atom, อื่นเป็น string; ชุดว่างหรือไม่มี label = ไม่ส่ง); `SearchKey::GmailRaw` (คำค้นของ Gmail:
    `X-GM-RAW`, ต้อง UTF-8 เมื่อมีอักษรนอก ASCII), `GmailThread`, `GmailMessage`, `GmailLabel`
  - **`Error`** — Closed (หลุด/เงียบนาน/BYE พร้อมเหตุผล) | Refused (NO) | Rejected (BAD) | Unsupported | Garbled | TooLarge
- **`ore-smtp`** — `Client<S>` ส่งทีละ command รอ reply (`250-…` จนถึง `250 …`, บรรทัดไม่เกิน 4 KiB, ไม่เกิน 256 บรรทัด);
  EHLO ด้วย `[127.0.0.1]` (ไม่ใช่ `localhost` ที่บาง server นับเป็น spam); STARTTLS แบบเดียวกับ IMAP (ต้องมี, ไม่มี byte ค้าง,
  EHLO ใหม่หลัง TLS); `sign_in` เฉพาะ `S: Private` (AUTH PLAIN ไม่งั้น AUTH LOGIN)
  - **`send(from, recipients, message)`** — สิ่งที่รู้ว่าจะไม่ผ่านตรวจก่อนพูดอะไร: ไม่มีผู้รับ, address ที่จะทำให้ command ขาด
    (ช่องว่าง, control, `<` `>`), address นอก ASCII บน server ที่ไม่มี SMTPUTF8 (builder ทำโดเมนเป็น A-label แล้ว จึงเหลือแค่ local part), ใหญ่กว่า SIZE ของ server (`TooLarge`);
    ผู้รับคนหนึ่งถูกปฏิเสธ = ไม่ส่งถึงใครเลย (`RecipientRefused` บอกว่าใคร) แล้ว RSET ให้ connection พร้อมข้อความถัดไป;
    ผู้รับเกินที่ server รับต่อฉบับ (452 หรือ 552 หลังรับมาแล้วบางคน ที่ code หรือคำของมันบอกว่าเป็นเรื่องจำนวนผู้รับ:
    `is_too_many_recipients`) = `TooManyRecipients { most }` ไม่ใช่ "ลองใหม่ทีหลัง" ที่ไม่มีวันผ่าน;
    dot-stuffing + CRLF ทุกบรรทัด, SIZE นับตาม RFC 1870 (ไม่นับจุดที่เติม)
  - **คำตอบหลังข้อความทั้งฉบับ** — รอได้ 10 นาที (`Wait`); ไม่มาหรืออ่านไม่ออก = `Uncertain` (server อาจรับไปแล้ว: outbox
    ไม่ส่งซ้ำเอง); connection หลุดระหว่างส่งข้อความ = `Closed` (ข้อความไม่จบ server ทิ้ง ส่งใหม่ได้ปลอดภัย). ข้อความไปแล้ว
    `quit` รอคำลาไม่เกิน `QUIT_TIMEOUT` (3 s): server ที่ไม่ลาไม่ถ่วงฉบับถัดไป
  - **`Error`** — Closed | Refused(`Reply`: code บอกว่ารอแล้วอาจได้ `is_transient`, credential ไม่ผ่าน `refuses_sign_in`) |
    RecipientRefused | TooManyRecipients | Unsupported | Unsendable | TooLarge | Garbled | Uncertain

## รหัสผ่าน (`ore-keychain`, `app/keys`)

รหัสผ่านของ account (app-specific password ของ iCloud, รหัสผ่าน IMAP, refresh token ของ account ที่ sign in บนหน้าของ
service) อยู่ในที่เก็บของระบบเท่านั้น
ไม่เคยลงไฟล์ของ Ore: keychain ของ login (macOS), Credential Manager (Windows), Secret Service (Linux: GNOME Keyring,
KWallet) ผ่าน keyring-core กับ store ของแต่ละ platform

- **`Keychain`** — `read(account) -> Option<Secret>`, `write` (แทนของเดิม แล้วอ่านกลับให้แน่ว่าเก็บไว้จริง: store ที่รับแล้วทำหาย
  fail ตอนนี้ ไม่ใช่ตอน sign in ครั้งถัดไป), `delete` (ไม่มีอยู่ = ลืมแล้ว), `replace` (แทนเฉพาะที่ยังมีอยู่ เป็นขั้นเดียวกับ
  การเปลี่ยนอื่นที่ผ่าน keychain ตัวนั้น → `false` ถ้าถูกลืมไปแล้ว: ไม่เขียนคืน). ทุก call อาจนาน (ระบบถามผู้ใช้ให้ปลดล็อก) →
  เรียกบน worker เท่านั้น
- **`SystemKeychain::new(service)`** — generic password ชื่อ service ของ Ore (`com.khonlabs.ore.accounts`) ต่อ account (ชื่อ
  = id ของ account); ไม่แตะระบบจนถูกขอครั้งแรก, ไปไม่ถึง (Linux ที่ไม่มี Secret Service) → `Unavailable` แล้วลองใหม่ครั้งถัดไป
  (Secret Service อาจเริ่มหลัง Ore); หลายอันที่ชื่อเดียวกัน (โปรแกรมอื่นเขียนด้วย) ถูกลบให้อันใหม่. `Error` เป็นประโยค
  (`Unavailable` / `Locked` / `Failed`) ที่ไม่เคยมีรหัสผ่านอยู่ข้างใน; `write` / `delete` / `replace` ถือ lock `changing` ตลอดการ
  เปลี่ยน — refresh token ที่ Microsoft ให้ใหม่ระหว่างที่ account ถูกลบ (sync worker แลกค้างอยู่ตอน `Keys` ลืม) จึงไม่ถูกเขียน
  กลับเป็น secret ที่ไม่มี account และไม่อยู่ในรายการให้ sweep
- **`MemoryKeychain`** — demo, scene และ test ไม่เคยแตะ keychain ของผู้ใช้ (`Outside::memory`)
- **`Secret`** (`ore-core`) — ข้อความที่ถูกเขียนทับเมื่อ drop (`zeroize`), debug print เป็น `Secret(…)`; อยู่ใน `ore-core`
  เพื่อให้รหัสที่พิมพ์ใน secure field เดินทางจาก form (feature) ถึง keychain เป็น `Secret` ตลอดทาง
- **`Credentials`** (`ore-sync`) — รหัสผ่านของ account อ่านจาก keychain ทุกครั้งที่ connection จะ sign in (เปลี่ยนในที่เก็บแล้ว
  connection ถัดไปใช้อันใหม่, ไม่ถือไว้ใน memory ระหว่าง connection) และอ่าน **ก่อน** ต่อ server: ไม่มีรหัส → `NoCredentials`
  โดยไม่แตะ network → sync ของ account เป็น `SignedOut` (กุญแจข้างชื่อ) และไม่มีเมลถูกส่งจนผู้ใช้ sign in;
  `Credentials::given(secret)` = รหัสที่ผู้ใช้เพิ่งกรอก ใช้ลอง sign in ก่อนเก็บ (`ore_sync::sign_in`)
- **secret ที่ต้องลืม** (`MailStore::secrets_to_forget`) — id ของ account ที่ที่เก็บของระบบอาจยังมี secret อยู่ทั้งที่ Ore
  ไม่มี account นั้นแล้ว; `remove_account` ใส่ id ลงรายการใน journal เดียวกับการลบ จึงลงไฟล์ใน transaction เดียวกัน (ตาราง
  `secret_to_forget`, V15) — ปิด Ore ก่อน worker ลืมทันก็ไม่มี secret ที่ไม่มีใครรู้ว่าต้องลืม; ออกจากรายการเมื่อ worker บอก
  ว่าลืมแล้ว (`secret_forgotten`) หรือ account ที่ id นั้นถูกเพิ่ม (`add_account`); `fresh_account_id` ไม่ให้ id ที่อยู่ในรายการ
- **app** — `Outside::own` ให้ `SystemKeychain` ตัวเดียวแก่ `Keys` และ `Providers` (`Outside::memory`: `MemoryKeychain`); ลบ account → `Keys::forget` บน
  worker `ore-keychain` ตามลำดับ, worker บอกผลเป็น `Said`: `Forgotten(id)` → `MailStore::secret_forgotten(id)`, ลืมไม่ได้ →
  `Failed` บอกผู้ใช้ ("The password for “…” is still kept: …. Ore tries again when it next opens."); เปิดไฟล์ (`Done::Loaded`) →
  `Keys::sweep(id)` ทุก id ในรายการ (เงียบเมื่อลืมไม่ได้: ยังอยู่ในรายการ ลองใหม่ครั้งหน้า); sign in ของ account ใหม่ใส่ id สุ่ม
  ลงรายการก่อนเก็บอะไร (ไม่ถูกรับ → sweep, ถูกรับ → `add_account` เอาออก) และรหัสที่ให้ใหม่กับ account ที่ถูกลบระหว่าง sign in
  ถูกใส่รายการแล้ว sweep; ปิด Ore รับ `Said` ที่เหลือก่อน save สุดท้าย; ลบและเลิกให้สิทธิ์ →
  `Keys::forget_and_revoke(id, name, revoker)`: worker อ่าน secret, ลืมมัน แล้วจึงให้ `Revoker` ใช้ secret ที่อ่านไว้ — ไม่มี secret
  หรือ service ไม่รับ → บอกผู้ใช้ (`unrevoked`: "Ore couldn’t end its access to “…”. The account is removed from this computer;
  remove Ore from that account’s security settings to end its access.") แต่ account และ secret ก็ไปแล้ว; copy ที่ไม่มีวิธีเลิก
  (`Servers::revoker` = `None`) ลืมและบอกทันที; ปิด Ore รอ (≤ 2 s) ให้ลืมที่ค้างอยู่. account ใหม่ได้ id สุ่มที่ไม่ซ้ำกับที่เคยมี รหัสผ่านที่ห้อยกับ id จึงไม่มีทางกลายเป็นของ account อื่น

## Sign in ผ่านเว็บ (`ore-oauth`)

account ของ Google และ Microsoft sign in บนหน้าของ service เองใน browser ของผู้ใช้ตาม OAuth 2.0 สำหรับ native app
(RFC 8252): Ore ไม่เคยเห็นรหัสผ่าน, refresh token คือ secret ของ account ใน keychain (ดูรหัสผ่าน)

- **`Client`** — endpoint ของ service (`authorize`, `token`, `revoke`), client id ของ Ore, scope; `secret` เฉพาะที่ service
  ขอ (desktop client ของ Google: ทุกสำเนาของ Ore มีมัน จึงไม่ใช่ความลับ — สิ่งที่พิสูจน์ว่า Ore ตัวที่ขอคือตัวที่แลกคือ PKCE);
  Microsoft (`ore_sync::graph::client`) เป็น public client: ไม่มี secret และไม่มี endpoint ให้ revoke, authority `common`
  (account ส่วนตัวและของที่ทำงาน), scope `openid offline_access User.Read Mail.ReadWrite Mail.Send`
- **`Authorization`** — หน้า sign in: `client_id`, `redirect_uri`, `response_type=code`, scope, `code_challenge` (S256 ของ `Pkce`
  verifier 32 byte สุ่ม), `state` (32 byte สุ่ม), `login_hint` เมื่อรู้ address; `code(query)`: `error=access_denied` →
  `Declined`, error อื่น → `Refused(เหตุผล)`, state ไม่ตรง → `Mismatched`, ไม่มี code → `Refused`
- **`Loopback`** — `127.0.0.1:<port ที่ระบบเลือก>` ฟังเฉพาะขณะ sign in รอ (redirect `http://127.0.0.1:<port>`); request แรกที่
  `/?…` คือคำตอบ: ตอบหน้า "You’re signed in / Ore wasn’t signed in — close this tab" (ไม่แสดง code กลับ, `no-store`,
  `no-referrer`) แล้วคืน query; อย่างอื่น (favicon) 404; ตอบหลังอ่าน head ของ request ครบ (ไม่เกิน 256 KiB รวม cookie ที่ app
  อื่นตั้งไว้ให้ address นี้) แล้วปิดฝั่งเขียน — สิ่งที่ browser ส่งมาแต่ยังไม่ได้อ่านตอนปิดทำให้ connection ถูก reset และหน้าหาย;
  connection ที่ browser เปิดไว้ก่อนแต่ไม่ถามอะไรถูกปิดหลัง 1 s;
  `Stopper::stop` จาก thread อื่น (ปุ่ม Cancel) → `Stopped`
- **`exchange` / `refresh` / `revoke`** — form POST ไป token server (escape ทุกอย่างนอก unreserved ของ RFC 3986 ให้ `+ / =`
  ใน token รอด); `Tokens { access, lasts (expires_in หรือ 1 ชม.), refresh, identity, tenant }`; `Identity` (email, name) และ `tenant`
  (claim `tid`: directory ที่ Microsoft เก็บ account) อ่านจาก ID token ที่มาจาก token server ตรง ๆ บน TLS
  (OpenID Connect Core §3.1.3.7) ไม่ตรวจ signature และไม่ใช้ให้สิทธิ์อะไร;
  ปฏิเสธ → `ServerError`: `invalid_grant` / `interaction_required` / `consent_required` / `login_required` / 401 →
  `SignInRefused` (ต้อง sign in ใหม่; 401 เฉพาะเมื่ออ่านคำตอบออก), 429 → `RateLimited`, อื่น ๆ ทั้งหมด (`invalid_client`, 5xx, หน้าเว็บ
  ที่มาแทนคำตอบ, 200 ที่ไม่มี token, ไม่มีคำตอบ) → `Unavailable` — ไม่มีอันไหนบอกอะไรเรื่องสิ่งที่ request จะขอ จึงไม่เคยเป็น `Refused`; `revoke` ส่ง token ใน body (ไม่อยู่ใน address/log), 400 = จบไปแล้ว
- **`SignIn`** — หนึ่งการ sign in: `begin(client, hint)` เปิด `Loopback` และสร้าง `Authorization`, `page()` = หน้าที่ให้ browser
  เปิด, `stopper()`, `finish(http)` รอผู้ใช้กลับมา แลก code แล้วคืน `Granted { refresh, access, identity, tenant }`; ไม่มี refresh
  token → `NoRefreshToken`; คำตอบที่ถูกปฏิเสธหรือปลอม (state ไม่ตรง) ไม่แลกอะไร. `Granted::signed_in(identity)` =
  `SignedIn { email, name, tenant, refresh }` ตามคนที่ app ยืนยันว่า sign in (ไม่มี address → `Refused`): ID token ของ Google หรือ
  `/me` ของ Graph ด้วย access token ที่ได้ — `preferred_username` ใน ID token ของ Microsoft อาจไม่ใช่ address ของ mailbox
- **`AccessTokens`** — ถือ access token ไว้จนเหลือ 1 นาที แล้วแลกใหม่ด้วย refresh token ที่อ่านจาก `Keep` (keychain) ตอนนั้น;
  `Mutex`: ทุก thread ของ account (worker, การส่ง) รอการแลกครั้งเดียวกัน; `rejected(token)` (service ตอบ 401) → ไม่แจก
  อีก; refresh token ที่ถูกปฏิเสธถาวรจำไว้คู่กับตัวมัน: ทุก request fail ทันทีโดยไม่ถามซ้ำจนมีตัวใหม่ใน keychain (sign in
  ใหม่); service ที่ให้ refresh token ใหม่ (Microsoft) → `Keep::replace` (`RefreshToken` = `Keychain::replace`: account ถูกลบ
  ระหว่างแลก → `NoCredentials`, ไม่เก็บ); นาฬิกา inject (`Clock`) — ทุกการอ่านเวลาผ่าน Rune

## Session IMAP (`ore_sync::imap`)

`ImapSession<D: Dial>` คือ `Session` ของ account ที่เก็บเมลบน IMAP: อ่านทีละ mailbox (`SyncScope::Mailbox`; `Account` =
Refused), ชื่อเมลบน server = `<mailbox>:<uidvalidity>:<uid>` (`names::Name`, อ่านจากขวาเพราะชื่อ mailbox มี `:` ได้) —
เมลที่ย้ายจึงได้ชื่อใหม่

- **connection (`link`)** — `Dial` ทำ connection ที่เข้ารหัสและ sign in แล้ว (`ImapServer`: TLS หรือ STARTTLS ตาม `Server`,
  รหัสผ่านอ่านจาก keychain ผ่าน `Credentials` ก่อนต่อทุกครั้ง ไม่ค้างใน memory); ทำเมื่อใช้ครั้งแรกแล้วเก็บไว้; ตัวที่เก็บไว้หลุด
  (server ตัด connection ที่นิ่ง) → ทำใหม่แล้วทำ call ซ้ำ *ครั้งเดียว* บอก call ว่าเป็นครั้งที่สอง (connection ใหม่ที่หลุดไม่ลองซ้ำ);
  Closed/Garbled/TooLarge ทิ้ง connection (ไม่รู้ว่าคำตอบถัดไปเริ่มตรงไหน); mailbox ที่เลือกอยู่จำไว้ (`Choose::AsItWas` ไม่
  SELECT ซ้ำ, sync ใช้ `Afresh` เพื่อได้ UIDNEXT/HIGHESTMODSEQ ของตอนนี้); mailbox ที่เมลถูกเอ่ยชื่ออยู่เลือกด้วย `Link::open` ที่เดียว
  (`perform`, การลบ, `refetch`, `source`): SELECT ที่ถูกปฏิเสธแปลว่าหายไป (`None`) เฉพาะเมื่อ LIST ไม่มี mailbox นั้นแล้ว; ยังมีอยู่ →
  `Refused` เพราะไม่รู้ว่าในนั้นเป็นอย่างไร จึงไม่มีการเปลี่ยนไหนถูกนับว่าทำแล้วทั้งที่ server ไม่ได้ทำ
- **error** — sign in ถูกปฏิเสธ (NO ใด ๆ ยกเว้น `[UNAVAILABLE]`) → `SignInRefused`; ไม่มีรหัสผ่าน → `NoCredentials`;
  หลุด/`[UNAVAILABLE]` → `Unavailable`; NO/BAD อื่น → `Refused`; อ่านไม่ออก → `Garbled`
- **mailbox (`folders`)** — SPECIAL-USE ก่อน (`\Sent \Drafts \Archive \Junk \Trash \All \Flagged`), INBOX ตามชื่อ, แล้วชื่อที่ใช้กัน
  ทั่วไปที่ชั้นบนสุด (Sent Messages, Deleted Items, Spam …); role ละไม่เกินหนึ่ง mailbox; `\Noselect`/`\NonExistent`/ชื่อที่
  ไม่ใช่ UTF-8 ข้าม; ไม่มี INBOX = Garbled; อ่านตามลำดับ Inbox, Sent, Drafts, Archive, ของผู้ใช้, Junk, Trash (All Mail กับ
  Flagged ไม่อ่าน: เป็นสำเนาของที่อื่น)
- **cursor (`names::Cursor`)** — `imap1 <validity> <next> <modseq|-> <oldest> <unlisted|->`: UIDVALIDITY ที่อ่าน, UID ที่เมลใหม่
  เริ่ม, mod-sequence ที่อ่าน flag ล่าสุด, UID เก่าสุดที่อ่านย้อนถึง, UID ที่เจอแล้วแต่ยังไม่ list (เขียนเป็น range); cursor ที่อ่าน
  ไม่ออกหรือ UIDVALIDITY เปลี่ยน → `reset` แล้วอ่านใหม่
- **sync (`reading`)** — ครั้งแรก `UID SEARCH ALL` เอา 200 ฉบับใหม่สุด (ที่เก่ากว่ารอ Load Older; `reached_end` เมื่ออ่านถึง UID 1);
  อ่านย้อน (`older`): `UID SEARCH UID 1:<oldest−1>` เอา 50 ฉบับใหม่สุด, `oldest` ลงไปที่ UID ต่ำสุดที่ list (หรือ 1 เมื่อไม่เหลือ
  ข้างล่าง); UIDVALIDITY เปลี่ยนหรือ cursor อ่านไม่ออก → ชุดว่าง;
  ครั้งต่อไป `UID SEARCH UID <next>:4294967295`; ที่เจอ list ใหม่สุดก่อนครั้งละ 50 (`more` จนหมด); จบ pass: ชื่อที่ store มีแต่อยู่
  mailbox/UIDVALIDITY อื่น → vanished, `UID SEARCH UID <ที่มี>` อันที่ไม่อยู่ → vanished, flag:
  CONDSTORE อ่านเฉพาะที่เปลี่ยนตั้งแต่ mod-sequence ของ pass ก่อน (`CHANGEDSINCE`; mailbox ไม่เปลี่ยน = ไม่อ่าน), ไม่มี
  CONDSTORE อ่านทั้งหมด
- **อ่านใหม่ (`refetch`)** — mailbox ที่หายไป → เมลของมัน vanished; ที่ server ไม่ยอมเปิด → `Refused` ให้เมลที่นี่คงไว้
- **list โดยไม่อ่านทั้งฉบับ** — FETCH `UID FLAGS INTERNALDATE BODYSTRUCTURE` + header field ที่แถวใช้ (รวม `LIST-ID LIST-POST
  LIST-UNSUBSCRIBE PRECEDENCE AUTO-SUBMITTED` ที่บอกหมวดของเมล) → `ore_mime::listing::listed`
  (ไฟล์แนบจาก BODYSTRUCTURE, ขนาด base64 นับแบบที่ decode แล้ว); preview จาก `BODY.PEEK[<part>]<0.4096>` (HTML 16384)
  command เดียวต่อ part ที่อยู่ตำแหน่งเดียวกัน; received = INTERNALDATE (ไม่มี → Date); เมลที่ BODYSTRUCTURE อ่านไม่ออก → FETCH
  ซ้ำเฉพาะฉบับที่ยังไม่ได้อ่านโดยไม่ขอโครง แล้ว list จาก header: ไม่มี preview, `Attachments::Unlisted` (มีไฟล์ไหมดูจาก Content-Type)
  จนอ่านทั้งฉบับ — ฉบับอื่นใน batch ไม่เสียอะไร
- **ทำ call (`changing`)** — ทีละ mailbox; ชื่อใต้ UIDVALIDITY เก่าหรือใน mailbox ที่หายไปข้าม (sync ครั้งหน้าบอกเอง); STORE
  +/− flag แล้วย้ายเมื่อ `Refile::To` มีที่เดียว (labels/หลายที่ = Refused); ชื่อใหม่จาก COPYUID (UIDPLUS), ไม่มี = sync เห็นเมล
  ออกจากที่หนึ่งเข้าอีกที่; ไม่มี MOVE = COPY แล้วลบ — ลองซ้ำ (`tries > 1` หรือ connection หลุดกลางทาง) หาสำเนาที่ครั้งก่อนทำไว้
  ด้วย Message-ID และขนาด (SEARCH HEADER หาแค่ text ข้างใน จึงตรวจ id ทั้งตัวของทุกอันที่เจอ; ขนาดแยกสำเนาจากเมลอื่นที่ id เดียวกัน
  เช่นเมลที่ส่งถึงตัวเองใน Inbox กับใน Sent; สำเนาหนึ่งคู่กับต้นฉบับเดียวตลอด call ไม่ว่าต้นฉบับอยู่ mailbox ไหน: `Copies`) จึงไม่ copy
  ซ้ำและไม่ลบต้นฉบับที่ไม่มีสำเนาจริง; DeleteForever = `\Deleted` + UID EXPUNGE เฉพาะที่ขอ
- **ค้น (`searching`)** — ทีละ mailbox ตามลำดับที่ sync อ่าน (All Mail/Flagged ไม่ค้น: เป็นสำเนาของที่อื่น; `AllMail` ไม่รวม
  Junk/Trash), ด้วย key ที่ query กลายเป็น (`UID SEARCH`): กลุ่มคำละ key (OR ระหว่างคำในกลุ่ม), คำ → `TEXT`/`FROM`/`TO`/`CC`/
  `SUBJECT`, คำที่เอาออก → `NOT`, วันที่ → `SINCE`/`BEFORE` เป็นวันใน `tz` (ใกล้สุดที่ IMAP ทำได้), `UNSEEN`/`SEEN`,
  `FLAGGED`/`UNFLAGGED`; ไฟล์ → `Refused` (IMAP ไม่มี key ให้); หน้าละไม่เกิน `limit` hit ใหม่ต่อ mailbox ใหม่สุดก่อนตาม UID,
  hit ที่ Ore มีมาด้วยฟรี; hit ที่เลย UID ที่ sync อ่านถึงซึ่ง Ore ไม่มีปล่อยให้ sync, mailbox ที่ UIDVALIDITY ไม่ตรงกับที่ sync อ่าน
  ข้ามจน sync อ่านใหม่; mailbox ที่ server ไม่ยอมค้นข้ามไป เว้นแต่ไม่ยอมเลยสักที่ (→ `Refused`); token = `imap-search1` แล้ว
  บรรทัดละ mailbox ที่ยังมีอีก `<validity> <below> <mailbox>`
- **draft** — APPEND ลง Drafts พร้อม flag + `\Draft` ลงวันที่ที่ save; ชื่อจาก APPENDUID, ไม่มี → เมลใหม่สุดที่ Message-ID ตรงกัน;
  แล้วลบสำเนาที่มันแทน (ที่หายไปแล้วข้าม; mailbox ของสำเนานั้น server ไม่ยอมเปิด → `Refused` ก่อน APPEND ไม่ให้มีสองฉบับ);
  ลองซ้ำ (connection หลุดหลัง APPEND หรือ `tries > 1`) → หาด้วย Message-ID ใน Drafts ก่อน: เก็บไว้แล้วก็ไม่ APPEND อีก
- **ส่งเมล (`ImapTransport<S: Submission, D: Dial>`)** — `send` ผ่าน SMTP (`smtp::submit`): connection ใหม่ต่อฉบับ (Ore ส่งไม่
  บ่อย, connection ที่เก็บไว้มีแต่จะเจอ server ที่ตัดทิ้ง) TLS หรือ STARTTLS ตาม `Servers.smtp` (`SmtpServer`), sign in ด้วย
  `Credentials`, QUIT เมื่อ connection ยังคุยกันรู้เรื่อง (server ตอบรับ/ปฏิเสธ, ตรวจไม่ผ่านก่อนพูด); คำตอบ → `ServerError`:
  หลุด → `Unavailable`, 530/534/535 → `SignInRefused`, 4xx (MAIL/RCPT/หลังข้อความ/AUTH 454) → `Unavailable`, 5xx/
  Unsupported/Unsendable/TooLarge → `Refused`, อ่านไม่ออก → `Garbled`, ไม่มีคำตอบหลังข้อความ → `SendError::Uncertain`;
  `file_sent` ผ่าน IMAP `Link` ของตัวเอง (ทำเมื่อ file ครั้งแรกแล้วเก็บไว้, หลุดทำใหม่ครั้งเดียว): SELECT Sent → หา Message-ID
  (ตรวจ id ทั้งตัว) → ไม่มีจึง APPEND สำเนา `adding_bcc` พร้อม `\Seen` ลงวันที่จาก Date
- **watch (`ImapWatch<D: Dial>`)** — connection ของตัวเอง (dial เมื่อเริ่ม บน thread ของ watch), ลงทะเบียน `HangUp` กับ
  `WatchHandle`, ไม่มี IDLE → `Unsupported`; หา Inbox ด้วย `LIST "" INBOX` (ชื่อตามที่ server สะกด — ตรงกับ scope ของ session) →
  EXAMINE → บอกข่าวของ scope หนึ่งครั้ง (เมลที่มาระหว่าง pass อ่าน mailbox กับ watch เริ่มอยู่ในนั้นแล้ว IDLE ไม่บอก) →
  `idle(9 นาที)` วนจนถูกหยุด (ต่ออายุก่อน 30 นาทีที่ server รอ และก่อน router ลืม connection ที่เงียบ); EXISTS/EXPUNGE/
  FETCH = ข่าวของ `SyncScope::Mailbox(INBOX)`; error → `Failed(failure(error))`; ถูกหยุดระหว่างรอ → `Stopped` ไม่ใช่ error ของ
  connection ที่ถูกวางสาย. watch แค่ Inbox: connection หนึ่งรอได้ mailbox เดียว และเมลมาที่นั่น — ที่อื่นรอ full pass
- **Gmail ผ่าน IMAP (`imap::gmail`, `GmailImapSession<D: Dial>`)** — account Gmail ที่ sign in ด้วย app password
  (`Provider::GmailImap`) อ่านเหมือน Gmail API: scope เดียว `SyncScope::Account`, `Organization::Labels`, เมลฉบับเดียวต่อข้อความ
  (ไม่ซ้ำใน Inbox/Important/label) และ Archive = เอา `\Inbox` ออก. server ที่ไม่มี X-GM-EXT-1 → `Refused` ("isn’t Gmail’s")
  - ที่ (`places::Places`) — folder ตาม SPECIAL-USE เท่านั้น (ไม่เดาจากชื่อ: label ชื่อ "Archive" ของผู้ใช้เป็น Custom) +
    `\Important`; folder ที่เก็บเมลจริงคือ All Mail, Trash, Spam (`Folder`) ไม่มี All Mail (ปิด Show in IMAP) → `Refused`
    ที่บอกให้เปิด; label ของเมล → mailbox ที่ file (`filed`: `\Inbox` → INBOX, `\Important`, `\Sent`, `\Draft`, label
    ของผู้ใช้ตามชื่อ folder; `\Starred` เป็น flag; Trash/Spam file ใน folder ของมันเอง); label ที่ไม่รู้จัก → LIST ใหม่ครั้งเดียว
    ยังไม่รู้จักก็จำไว้ว่าซ่อนจาก IMAP (`hidden`) ไม่ถามอีก; mailbox → สิ่งที่พูดกับ Gmail (`said`: label, folder Trash/Spam,
    หรือ `Fixed` ที่ Gmail file เองเช่น Sent/Drafts/All Mail/Starred)
  - cursor (`cursor::AccountCursor`) — `gmail-imap1` แล้วบรรทัดละ folder `<all|trash|spam> <cursor ของ IMAP> <ชื่อ folder>`;
    folder ที่ชื่อเปลี่ยนหรือ UIDVALIDITY เปลี่ยน → อ่าน folder นั้นใหม่ (ชื่อเก่า vanished) ที่เหลือคงไว้
  - อ่าน (`reading`) — แต่ละ pass SELECT ทุก folder ใหม่ (UIDNEXT/HIGHESTMODSEQ ของตอนนี้) แล้ว list ครั้งละ folder ละ batch
    (All Mail ก่อน) พร้อม `X-GM-LABELS X-GM-THRID`; `thread_hint` = X-GM-THRID เป็นเลขฐาน 16 (ตัวเดียวกับ `threadId` ของ
    Gmail API); จบ pass ตรวจ label/flag ที่เปลี่ยน (CHANGEDSINCE) → `placements` + `flags`; `older` อ่านย้อน folder แรกที่ยังไม่ถึงต้น;
    Trash/Spam ที่ Gmail ไม่ยอมเปิด (`Closed`) → อ่านที่เหลือต่อ cursor ของมันคงเดิมและเมลของมันไม่ vanished; All Mail เปิดไม่ได้ = sync ล้ม
  - เปลี่ยน (`changing`) — `Steps::of(work)`: flag, label ที่ใส่/เอาออก, folder ที่ย้ายเข้า (Trash/Spam), ออกจาก Trash/Spam;
    ทีละ folder: label → `uid_store_labels`; เข้า Trash/Spam → MOVE (COPYUID ให้ชื่อใหม่); ออก → MOVE ไป INBOX แล้วหาชื่อใหม่ใน
    All Mail จาก UIDNEXT เดิมด้วย X-GM-MSGID (ไม่ค้น: index ของ Gmail ช้า) แล้วใส่ label ที่ขอ และเอา `\Inbox` ออกถ้าไม่ได้ขอ;
    `DeleteForever` = MOVE ไป Trash แล้วหาด้วย X-GM-MSGID แบบเดียวกันและ EXPUNGE ที่นั่น (ใน Trash/Spam EXPUNGE เลย);
    connection หลุดหลัง MOVE (`moving::Underway`): session จำ X-GM-MSGID และ UIDNEXT ของที่ปลายทางไว้ตั้งแต่ก่อนย้ายจน call เสร็จ
    ลองซ้ำจึงหาเมลเจอที่ปลายทางแล้วทำต่อจนจบ; เปิด Ore ใหม่แล้วไม่มีอะไรให้จำ (ชื่อเดิมใน Trash ไม่บอกอะไรแล้ว) → `Refused`
    ไม่ใช่ "ทำแล้ว" ให้ sync ถัดไปบอกว่าเมลอยู่ไหน; draft = APPEND ลง Drafts แล้วหาชื่อใน
    All Mail จาก UIDNEXT ด้วย Message-ID, ลบสำเนาที่มันแทนถาวร
  - ค้น (`searching`) — `X-GM-RAW` ด้วยคำค้นแบบ Gmail API (`gmail::query::words`) ใน All Mail (+ Trash/Spam เมื่อค้นทุกที่),
    mailbox ที่เลือก = `X-GM-LABELS` ของมันใน All Mail; conversation = `X-GM-THRID` จาก hint (ไม่มี → Message-ID)
  - `GmailImapTransport` — ส่งผ่าน `smtp.gmail.com` ซึ่ง file ใน Sent เอง (`keeps_sent`, `file_sent` ไม่ทำอะไร);
    `ImapWatch::all_mail` — IDLE บน All Mail (`\All`) ซึ่งมีทั้งเมลที่เข้าและที่ส่ง → ข่าวของ `SyncScope::Account`
- **test** — `testing::TestServer`: IMAP server ใน memory ที่เก็บ mailbox, UID, flag, mod-sequence จริง และพูดกับ `Client`
  ตัวเดียวกับของจริงผ่าน connection ใน memory (เอา capability ออกได้ทีละตัว, ตัด connection ที่ command ถัดไปหรือหลังทำ command
  ที่ระบุเสร็จ (`hang_up_after`), ไม่ยอมเปิด mailbox, ปฏิเสธบรรทัดที่ยาวเกิน 8 KB, เขียน BODYSTRUCTURE ซ้อนจริงรวมเมลที่แนบมา
  หรือแบบที่อ่านไม่ออก (`garble_structure`), เปลี่ยนรหัสผ่าน, ให้เลขใหม่,
  `TestServer::gmail()` เป็นของ Gmail (All Mail/Trash/Spam เก็บเมลพร้อม label, folder ของ label แสดง All Mail ใต้ label
  นั้น และสิ่งที่ย้ายหรือ APPEND เข้าไปลง All Mail พร้อม label; FETCH/STORE/SEARCH ของ X-GM-EXT-1);
  สิ่งที่เกิดระหว่าง IDLE ตาม script: `while_idle([Idle::Deliver/Flag/Expunge/Quiet/Bye])` ทีละ IDLE, หมด script = วางสาย);
  มี test รอบเต็มกับ `MailStore` จริง (archive ที่นี่ → call → ชื่อใหม่ → sync: เมลเดิมอยู่ใน Archive ฉบับเดียว);
  `smtp::testing::TestSmtp`: SMTP server ใน memory (AUTH PLAIN, MAIL/RCPT/DATA, เก็บสิ่งที่รับ, ตอบขั้นไหนก็ได้แทนครั้งเดียว,
  วางสายหลังข้อความ) พูดกับ `ore_smtp::Client` ตัวจริง

## เมลบน disk (`ore-store`, `app/disk`)

memory ถือสิ่งที่หน้าต่างวาด (account, mailbox, header ของเมล); disk ถือ fact ทั้งหมดรวม body. ส่วนที่คำนวณได้
(conversation, list ของแต่ละ mailbox) คำนวณใหม่ตอนโหลด ไม่เก็บ จึงไม่มีทางค้าง

- **`MailStore` จด journal** — id ของ record ที่เปลี่ยน + body และไฟล์แนบที่เพิ่งมา (`set_body`, `set_file`);
  `take_changes()` อ่านแต่ละ record ตามที่เป็น *ตอนนี้* เป็น `Changes` (เมลที่ read, flag แล้ว archive ใน frame เดียว
  เขียนครั้งเดียว); store ไม่เก็บ body หรือ bytes ของไฟล์เอง
- **`ore_store::Database`** — SQLite ไฟล์เดียว (WAL, `synchronous=normal`, foreign keys, `secure_delete`: แถวที่ลบและ page
  ที่ว่างถูกเขียนทับด้วยศูนย์): `save(&Changes)` ใน
  transaction เดียว (record update ที่เดิม ไม่ลบแล้วสร้างใหม่ — body และการ file ไม่หาย; เมลที่ถูกลบออกก่อน เมลที่ใหม่เข้าทีหลัง:
  draft ที่ถูก file ใหม่ใน save เดียวกันจึงไม่ชนกับแถวเดิมของมัน; account ที่ถูกลบออกหลังสุด: draft ที่ย้ายออกจากมันแล้วไม่ไปกับมัน),
  `load()` → `Saved` → `MailStore::restore`, `body(id)` อ่านทีละ body. ไฟล์ของ draft ที่ bytes หายไปถูกละไว้ตอน `load` (Ore
  เปิดได้ draft เปิดได้) แล้ว `restore` list ไฟล์ที่เหลือใหม่ตามที่มันอยู่ตอนนี้ (`list_files_left`) เพราะไฟล์ของ draft หากันด้วยลำดับ
  - ไฟล์แนบ: ตาราง `file` (message, part → BLOB) เป็นที่เดียวที่ bytes อยู่ ไม่ว่ามากับเมลทั้งฉบับ (ore-mime
    `Content::files`) หรือ provider ดึงทีละ part ภายหลัง; `write_file(id, part, &mut impl Write)` อ่านด้วย incremental
    blob I/O ทีละช่วง ไฟล์ใหญ่จึงไม่เคยอยู่ใน memory ทั้งก้อน; ลบเมล → ไฟล์ไปด้วย (`ON DELETE CASCADE`)
  - schema เป็น `STEPS` ของ migration; `user_version` บอกว่าไฟล์อยู่ version ไหน — ไฟล์จาก Ore ที่ใหม่กว่าถูกปฏิเสธ
    โดยไม่แตะ; ค่าที่ไม่รู้จัก (tag, flag, list) เป็น `Error::Corrupt` ไม่เดา
  - kind เก็บเป็น tag คงที่ (`codec::Tagged`, match ครบทุก variant) ไม่ใช้ชื่อที่แสดงผู้ใช้ ไม่ใช้ตัวเลข
  - draft ที่เขียนที่นี่: ตาราง `draft` (V4) ข้างเมลที่มัน file ไว้ใน Drafts (field ตามที่พิมพ์, signature ที่ Ore วาง) — body ของเมล
    คือ text ของมัน ไฟล์คือไฟล์ของเมล; `Changes::draft(id)` มากับเมลนั้น
  - เมลที่ส่งแล้วยังไม่ไป: ตาราง `outbox` (V5) — ดูหัวข้อส่งเมล
  - `MessageId` ไม่ถูกใช้ซ้ำแม้เมลถูกลบถาวรแล้ว: ตาราง `last_message` (V28) เก็บ id ล่าสุดที่เคยให้ (`Changes::last_message` → `Saved::last_message`) เพราะแชต,
    notification และแท็บที่จำไว้อ้างเมลด้วย id ได้นานกว่าตัวเมล; ถ้าใช้ซ้ำ แชตจะแนบเมลใหม่ที่ผู้ใช้ไม่ได้เลือกไปให้ผู้ให้บริการ AI. ไฟล์จากก่อน V28 เริ่มนับต่อจาก id สูงสุดทั้งใน
    `message` และใน `chat`. V27 ไม่ทำอะไรแล้ว (เคยสร้างตาราง `note` ของ feature ที่เอาออก) แต่เลขยังอยู่ เพราะไฟล์ที่ผ่านมันมาแล้วมีอยู่จริง
  - รูปที่ผู้ใช้วางในข้อความของ draft และ Outbox: ตาราง `draft_picture` / `outbox_picture` (V22, `pictures.rs`)
  - รูปแบบข้อความของ draft และ Outbox: column `formatting` (V21, `formattings.rs`: บรรทัดเป็น token `p b0 n1 c q` แล้ว mark
    ทีละตัว) — ไม่มีรูปแบบคือ NULL
  - ขนาดของเมลบน server: column `message.size` (V23, bytes; NULL = server ไม่บอก หรือเมลที่เก็บก่อน V23 จนกว่า server
    จะ list มันอีกครั้ง) — IMAP `RFC822.SIZE`, Gmail `sizeEstimate`, demo ความยาว source; Outlook ไม่บอก
  - filter และ address ที่ block ของ account: column `account.filters` (JSON, `filters.rs`) และ `account.blocked` (list) (V24)
  - mailing list ของเมล: column `message.list_id` (header `List-Id`; NULL = ไม่ได้มาทาง list หรือเก็บก่อนมี column นี้) —
    Outlook ให้เฉพาะเมื่อ Exchange เก็บ header นั้นไว้เป็น MAPI property
  - หมวดของเมลและผู้ส่งที่จัดเข้าแท็บ: column `message.category` (tag ของ `Category`) และ `account.sorted` (JSON, `sorted.rs`)
    (V25; เมลที่เก็บก่อน V25 ได้หมวดที่ Ore เดาจากที่เก็บไว้: ผู้ส่ง หัวเรื่อง และวิธีเลิกรับของ body)
  - เมลที่ snooze ไว้: ตาราง `snooze` (V17: message → until, `ON DELETE CASCADE`); `Changes::snoozed(id)` มากับเมลนั้น
  - วิธีเลิกรับ list ของเมล: `body.unsubscribe_by` + `body.unsubscribe` (V18: `one-click` / `mail` / `page` + link; `codec::unsubscribe`)
  - เมลที่ mute ไว้กับ conversation: ตาราง `mute` (V19: message, `ON DELETE CASCADE`); `Changes::muted(id)` มากับเมลนั้น
  - สิ่งที่ server มี (V6): `mailbox.remote` (ชื่อของ mailbox บน server), `server_copy` + `server_filed` (ชื่อของเมลบน
    server, flag และที่ file ตามที่ server บอกล่าสุด; `Changes::server_copy(id)` มากับเมลนั้น เหมือน draft), `sync_progress`
    (cursor + `reached_end` ต่อ scope; scope เก็บเป็นข้อความ `account` / `mailbox:<ชื่อ>` — `codec::scope`). ไม่มี UNIQUE บนชื่อ:
    ใน `Changes` ชุดเดียวชื่อหนึ่งย้ายจากเมลเก่าไปเมลใหม่ได้ — `MailStore::restore` เป็นที่ตรวจว่าชื่อหนึ่งเป็นของเมลเดียว
  - สิ่งที่ draft และเมลที่ส่งแล้วต้องรู้ให้ไปต่อเหมือนเดิม (V29; NULL = เก็บก่อนมี): `outbox.filed_as` (ฉบับใน Sent ที่นี่ซึ่งสำเนาที่
    ยังต้อง file คือฉบับเดียวกัน), `server_copy.wording` (`Wording` ของ draft ที่ server แก้ในที่), `attachment.given_name`
    (ชื่อไฟล์ตามที่ผู้ใช้ตั้ง เมื่อชื่อที่แสดงถูก sanitize ไปแล้ว: ที่ส่งออกคือชื่อของผู้ใช้)
  - สิ่งที่ขอ server (V7, `ore_store::requests`): `request` + `request_mailbox` (`in`/`out`), `waiting` (เวลาที่เปลี่ยนล่าสุด),
    `doomed` (account + ชื่อ); ทั้งหมดห้อยกับ `server_copy` หรือ account จึงหายตามกัน; `Changes::request(id)` /
    `waiting(id)` มากับเมลนั้น, `doomed()` / `undoomed()`
  - draft ที่กำลังไป server (V8): `upload` (save ล่าสุด: `stamp` + ที่ upload อยู่) ห้อยกับ `draft` จึงหายตามกัน;
    `Changes::upload(id)` มากับเมลนั้น; โหลดกลับ `Asked` → `Due` ทันที (ไม่รู้ว่า server เก็บไว้หรือยัง: sync หาด้วย draft id)
  - draft ที่ server ไม่ยอมเก็บ (V14): `refused_draft` (เหตุผลที่ server ให้) ห้อยกับ `draft` เหมือน `upload` และไม่อยู่พร้อมกัน
    ในเมลเดียว (`Upload::Going` เขียน `upload` ลบ `refused_draft`, `Refused` กลับกัน, ไม่มีทั้งสองลบทั้งสอง): ปิด Ore แล้วเปิด
    draft ก็ยังรอใน Outbox
  - server ของ account (V9): `account_server` (account + protocol `imap`/`smtp` → host, port, security, username);
    `account.provider` เก็บแค่ชนิด (`codec::provider_tag`: Outlook ส่วนตัวเป็น `microsoft-personal`, ของที่ทำงานหรือโรงเรียน
    เป็น `microsoft` ซึ่งเป็น tag ที่ Ore ก่อนนี้เขียนให้ทุก Outlook จึงอ่านเป็นของที่ทำงาน, Gmail ที่ sign in ด้วย app password เป็น `gmail-imap`) — iCloud/IMAP/`gmail-imap` ต้องมีครบสองแถว ชนิดอื่นไม่มีเลย, ขาด/เกิน/port
    เกิน u16 → `Corrupt`; save account อีกครั้งเขียนแถวของมันใหม่ทั้งหมด. รหัสผ่านไม่เคยลงไฟล์นี้. Ore ก่อน V9 เพิ่ม account
    แบบนี้ไม่ได้ V9 จึงแค่สร้างตาราง
  - logo ของ domain (V11): ตาราง `logo` — ไม่ใช่เมล ไม่ผ่าน `Changes` (ดู Avatars)
  - ไฟล์ที่ server ยังไม่ list (V12): `message.unlisted_files` — NULL = list แล้ว (แถว `attachment` คือไฟล์ทั้งหมด),
    0/1 = `Unlisted { files }`; เมลที่ไม่ list แต่มีแถว `attachment` → `Corrupt`
  - ปฏิทิน (V13, `ore_store::calendar`): `calendar_account` (สี, ค่าตั้ง, kind ที่ service ไม่รับ, token ของรายชื่อ),
    `calendar` (+ ระยะที่อ่าน: `unread` / `glimpsed` / `read` + token / `rereading` + since), `calendar_event` (สำเนาของ
    service ทีละแถว คีย์ = ปฏิทิน + id ของ event + instance เป็นข้อความ `day:<วัน>` / `at:<เวลา>` / `''`), `calendar_request`
    (`Work` + stage เป็นคอลัมน์เหมือนคำขอของเมล); event และคำขอห้อยกับปฏิทินจึงหายตามกัน. `save_calendars(&CalendarChanges)`
    / `load_calendars()` → `SavedCalendars` → `CalendarStore::load` แยกจากเมลทั้งหมด (ไม่มี foreign key ไปที่ `account`):
    ปฏิทินที่อ่านไม่ได้ `clear_calendars()` แล้วอ่านจาก service ใหม่ได้โดยไม่แตะเมล
    - ส่วนที่ database ไม่เคยมองเข้าไป (ตัว event, ปฏิทิน, สี, `Work`) เป็น JSON คอลัมน์เดียว เขียนและอ่านด้วยมือทีละ field
      (`calendar/json.rs`, ไม่มี serde ใน domain): รูปของไฟล์คงที่แม้ชนิดใน code เปลี่ยนชื่อ; field ที่เป็นค่าศูนย์ (none,
      false, 0, ข้อความหรือ list ว่าง) ไม่เขียน และ field ที่ไม่มีอ่านเป็นค่าศูนย์ — field ที่เพิ่มทีหลังอ่านไฟล์เก่าได้โดยไม่ต้อง
      migrate; kind เป็น tag คงที่ (macro `tags!` บน `codec::Tagged`) หรือ object ที่บอก kind ใน `type`; รูปที่ไม่มี Ore
      เขียน และแถวที่อยู่ใต้ id ของแถวอื่น เป็น `Corrupt`
  - account ที่ถูกลบ: `Changes::removed_accounts()` → `DELETE FROM account` แถวเดียว ที่เหลือ (aliases, mailbox, เมล,
    outbox และทุกอย่างที่ห้อยกับมัน) ตามไปด้วย `ON DELETE CASCADE`; เมลของมันอยู่ในเมลที่ลบด้วย จึงออกจาก search ตามทางปกติ
  - secret ที่ต้องลืม (V15): `secret_to_forget` (account id, ไม่มี foreign key: account ไปแล้ว) — `Changes::secrets_to_forget()`
    / `secrets_forgotten()`, save ใน transaction เดียวกับการลบ account
  - `scrub()` — ร่องรอยที่ `secure_delete` ไม่ถึง: FTS5 `optimize` ของ `search_words` และ `search_thai` (index เก็บคำของแถวที่ลบ
    ไว้จนรวม segment) แล้ว `wal_checkpoint(TRUNCATE)` (WAL เก็บภาพของ page ก่อนลบ); มีโปรแกรมอื่นอ่านไฟล์อยู่ (checkpoint ไม่ครบ)
    → `SQLITE_BUSY` ไม่ใช่สำเร็จแบบเงียบ ๆ. scrub ที่ค้างอยู่ในไฟล์ (V15 `scrub_due`, แถวเดียวหรือไม่มี): save ที่ลบ account เขียน
    ใน transaction เดียวกัน, scrub ที่จบเอาออก — ล้มหรือถูกปิด Ore ตัดกลางทางก็ยังค้างเมื่อเปิดไฟล์ครั้งหน้า (`scrub_due()`)
- **disk thread (`app/disk.rs`)** — `rune::task::serve` ทำ job ทีละอันตามลำดับที่ส่ง (Open → Empty → Save → Body
  → WriteFile → Close): body และไฟล์ที่ขอหลัง save จึงเจอเสมอ; logo (`RecallLogo` / `KeepLogo` / `ClearLogos`) ใช้ queue
  เดียวกัน
  - `App::poll` ทุก frame: รับผลจาก disk → ส่ง `take_changes()` ของ `MailStore` และ `CalendarStore` ไป save ใน job
    เดียว (`Save(Changes, CalendarChanges)`, ไม่ส่งถ้าว่างทั้งคู่; เขียนคนละ transaction) → ค่อยขอ body (หลัง save ใน queue)
  - save ที่ fail (disk เต็ม) ถูกเก็บไว้ใน thread แล้ว merge กับ save ถัดไป (record ที่ใหม่กว่าทับ: `Changes::merge`,
    `CalendarChanges::merge`), ลองอีกทุก `SAVE_AGAIN` (30 s) แม้ไม่มีอะไรเปลี่ยน และอีกครั้งตอน `Close`; ระหว่างนั้น body อ่านจากที่
    ยังไม่ได้เขียน; บอกผู้ใช้ครั้งเดียวตอนเริ่ม fail (`notice`)
  - save ที่ลบ account → `Database::scrub` หลัง save ทั้งสองสำเร็จ; ไฟล์บอกว่ายังค้าง (`scrub_due`) จึงลองอีกครั้งตอน `Close`
    และหลังเปิดไฟล์ครั้งหน้า (หลังส่งเมลให้หน้าต่างแล้ว) — ไม่ได้ก็เงียบ: account และเมลของมันหายจากหน้าต่างแล้ว ที่เหลือคือร่องรอย
    ที่ครั้งถัดไปล้าง
  - เปิดไฟล์โหลดปฏิทินต่อจากเมล (`Done::Loaded(Loaded { mail, calendars, calendars_unread })`): ปฏิทินที่อ่านไม่ได้ถูกล้าง
    (`clear_calendars`) ให้อ่านใหม่จาก service, เมลเปิดตามปกติ และผู้ใช้ได้ notice ว่าการแก้ event ที่ยังไม่ได้ส่งหายไป
  - `on_quit` / `on_close` → `App::close`: ส่ง draft ที่เปิดอยู่ไป save ก่อนรอ server ใด ๆ (ถูกบังคับปิดระหว่างรอก็ไม่เสียสิ่งที่พิมพ์)
    แล้ว save สิ่งที่ server ตอบและรอไฟล์ปิดไม่เกิน 5 s — ครั้งเดียวที่ UI thread รอ disk. ก่อนหน้านั้น
    `on_quit_request` → `App::may_quit` ถามเมื่อข้อความที่เขียนอยู่จะหาย (ดู "ออกจาก Ore" ใน Composer)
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
  ใน database ใน memory: ไม่อ่านหรือเปลี่ยนเมลจริงของใคร และไฟล์ที่เปิด/บันทึกอยู่ใน folder ของมันเอง (`DEMO_ID`: ตอนเริ่ม Ore
  ล้าง folder ที่ run ก่อนเขียนไว้ ซึ่งของ Ore จริงอาจเปิดค้างอยู่ในแอปอื่น); store สร้างทันทีจึงใช้กับ scene ได้. `--demo` เพิ่ม demo account
  (`add_demo_account`: "Demo", `Provider::Demo`) ข้าง account ของ fixture ซึ่ง sync กับ server ใน memory จริง ๆ;
  snapshot ไม่มี — scene ที่แสดงมัน (`demo-account`, `offline`, `sign-in`) เพิ่มเองในสภาพที่ run ก่อนทิ้งไว้ (sync แล้ว
  ยังไม่ดาวน์โหลด) ผ่าน `Syncing` + `ore_sync::run` เดียวกับ worker

## ค้นหา (`message-list`)

ช่องค้นหาอยู่บนสุดของ list (⌘F เข้า, Return ไปที่ผลลัพธ์โดยเปิดอันแรกถ้ายังไม่ได้เปิดอันไหน แล้ว ↑/↓ เลื่อนต่อ,
Escape ล้างช่อง ถ้าว่างแล้วก็ออกจากช่อง) รับ operator แบบ Gmail (`SearchQuery::parse`) และค้นขณะพิมพ์

- **สิ่งที่ store รู้เกินตัวเมล** — `category:` (`Categories`: set ของหมวด; `-` = หมวดที่เหลือ, `OR` ระหว่างหมวด = รวม, วางข้างกัน =
  ต้องอยู่ทั้งคู่ ซึ่งไม่มี), `is:important`, `is:muted` ตัดสินด้วย `MailStore::stands(query, message)` (`category_of` — ผู้ส่งที่จัดเองชนะ,
  `importance`, `is_muted`) ข้าง `Matcher` ที่เห็นแค่ตัวเมล; ทั้งการค้นและ filter ของ account ใช้สองตัวนี้ด้วยกัน; `in:snoozed` =
  `Location::Snoozed`, `in:important` = role Important; ชื่อหมวดที่ Ore ไม่มี (`category:purchases`) เป็นคำธรรมดา
- **`list:`** — `Field::List` หาใน `Message::list_id` (header `List-Id`: ชื่อ list + id); พิมพ์เป็น address ได้
  (`search::list_id`: `@` → `.` แบบที่ header เขียน); เมลที่เก็บก่อนมี column นี้ไม่รู้ list จนกว่า server จะ list มันอีกครั้ง
- **state machine** — `search::Search`: `Off` | `Finding { query, asked, shown }` | `Found(Found)`;
  event `Typed` / `Found` / `Changed`, effect `Find(BodySearch)` ที่ host ส่งให้ disk (`find_in_bodies`)
  - ระหว่างรอ list แสดงผลเดิม (หรือ scope) ต่อจนคำตอบของคำค้นล่าสุดมา: ไม่กระพริบเป็นว่างระหว่างพิมพ์
  - รับคำตอบเฉพาะ `answered == asked` (needles + `text_revision`) — คำตอบของคำค้นเก่าหรือ text เก่าทิ้งไป
  - คำค้นที่ไม่มีคำให้หาใน body (เช่น `is:unread`) เป็น `Found` ทันทีโดยไม่ถาม disk
- **text ของเมลเปลี่ยน** — `MailStore::text_revision()` ขยับเมื่อสิ่งที่ search อ่านเปลี่ยน (เมลใหม่, preview, body,
  `replace`) แต่ไม่ขยับกับ read/flag/การ file; `App::poll` เรียก `message_list::refresh` → หาใหม่เฉพาะเมื่อจำเป็น
- **disk** — `find_in_bodies` / `cut_excerpts` ส่ง `take_changes()` ไป save ก่อนเสมอ (disk ทำตามลำดับ จึงเห็นการเปลี่ยนล่าสุด);
  `Job::Find { nth }` ถูกข้ามถ้ามี find ใหม่กว่าถูกขอแล้วก่อนถึงคิว (`AtomicU64` ร่วมกับ thread) — พิมพ์เร็วไม่ทำให้คิวยาว
- **แถว** — `rows` เป็น `Selector` ที่ key ด้วย `Listing` (`Scope(scope, tab)` | `Search { query, found_at, area, servers }`) + `revision()`
  (`servers` = เลขการค้นบน server, จำนวน hit, frontier); ผลค้นหา = `MailStore::search(query, area, now, tz, hits, servers)`
  เรียงใหม่สุดก่อน (รวม hit ของ server: ดู ค้นบน server); หัว list เป็น "Search" และนับ "N results"
- **ค้นที่ไหน** — All Mail เป็นค่าเริ่ม; เปิด scope อื่นอยู่ก็เลือก "Search in" (SegmentedControl) เป็น scope นั้นได้; `in:` ใน
  คำค้นชนะเสมอ; เลือก scope ใน sidebar คือไปที่ scope นั้น จึงจบการค้นหา; ไม่เจอ → "No Results" (ค้นแค่ scope ก็บอกให้ลอง All Mail;
  ระหว่างที่ server ยังค้นอยู่เป็น "Searching…" แทน)
- **excerpt** — แถวที่อยู่บนจอ (`on_visible_rows`) ขอ excerpt รอบคำแรกที่เจอ (`ore_core::search::excerpt`: ย้อนไม่เกิน 24
  grapheme ไปต้นคำ, ยาวไม่เกิน 200, ขึ้นต้น "…" เมื่อเริ่มกลางข้อความ) แทน preview; `Excerpts` จำต่อชุดคำ ขอแต่ละเมลครั้งเดียว
  และทิ้งคำตอบของชุดคำเก่า; คำที่เจอเป็นตัวหนา (`widgets::marked_text`) ทั้งผู้ส่ง หัวเรื่อง และบรรทัด body

## แท็บของ Inbox (`ore_core::category`, `store/sorting.rs`, `message-list/tabs`, `reader/sorting`, `settings/general`)

แบบ Gmail: เหนือ list ของ inbox มีแท็บ All (ซ้ายสุด, ค่าเริ่ม) แล้ว Primary, Promotions, Social, Updates, Forums ตามที่เปิดไว้ —
แท็บเป็นมุมมองที่กรองเมลชุดเดิม ไม่ใช่ mailbox: เมลไม่ย้ายไปไหน ทุก scope อื่นและการค้นหาเห็นเมลครบเหมือนเดิม

- **หมวดของเมล** — `Message::category` (`Category`: Primary / Promotions / Social / Updates / Forums) ได้ตอนเมลมาถึง จาก
  `Header::category`: Gmail ใช้ label `CATEGORY_*` ของมันอย่างเดียว ตามเมื่อมันเปลี่ยนด้วย (ดู Gmail › label) ที่อื่น Ore เดา (`Category::guess(from, subject,
  traits)`): เมลที่คนเขียนอยู่ Primary เสมอ ไม่ว่าเขียนอะไร; เฉพาะเมลที่เครื่องหรือ list ส่ง (`Traits` จาก header: `List-*`,
  `Precedence`, `Auto-Submitted`; หรือ local part ของเครื่อง `noreply` `billing` `calendar`…) ไปที่อื่น — domain ของ social
  network → Social, list ที่สมาชิกเขียนถึงกัน → Forums, ใบเสร็จ/การจอง/รหัสผ่าน → Updates (แม้ร้านส่ง), ข้อเสนอหรือ address
  การตลาด → Promotions; server บอกหมวดใหม่ (Gmail) → `upsert` เปลี่ยนตาม
- **ผู้ส่งที่จัดเอง** — `Action::Sort(Category)` (undo ได้, ไม่ขอ server): จัดผู้ส่งของเมลที่เลือกเข้าแท็บนั้นใน
  `Account::sorted` (`SortedSender { email, category }`, ไม่สนตัวพิมพ์) → เมลของคนนั้นใน account นั้น ทั้งที่มีแล้วและที่จะมา
  อยู่แท็บนั้น; จัดเข้าหมวดเดิมไม่เปลี่ยนอะไร; notice "Moved to Promotions"
- **หมวดที่แสดง** — `MailStore::category_of(id)` = ที่ผู้ส่งถูกจัด ไม่งั้นหมวดของเมล (account iCloud: Primary เสมอ ไม่ใช้ที่ Ore เดา,
  `Provider::has_categories`); `tab_of(id, tabs)` พับหมวดที่ปิดอยู่เข้า
  Primary; `in_tab`, `unread_in_tabs(listed, tabs, conversations)` → `TabCounts` (นับ conversation เมื่อรวม conversation)
- **เปิดแท็บไหน (`Tabs`)** — bitset ของหมวดนอก Primary (`Tabs::DEFAULT` = Promotions + Social + Updates, Forums ปิด);
  Primary มีเองเมื่อเปิดอย่างน้อยหนึ่ง; ไม่เปิดเลย → ไม่มีแถบ; Settings › General › Inbox Tabs สวิตช์ต่อหมวด
  (`Choice::InboxTabs`, `inbox.tabs` = list ของ `Category::name`)
- **แถบ (`message-list/tabs`)** — แสดงเหนือ list เฉพาะ scope ที่เป็น inbox (All Inboxes หรือ mailbox `MailboxRole::Inbox`) และ
  ไม่ใช่ผลค้นหา; `MessageList::tab: Option<Category>` (None = All) เป็นของทุก inbox, เริ่มที่ All ทุกครั้งที่เปิด Ore;
  `rune_kit::headless::Tabs` (tablist, ←/→) แต่ละแท็บเป็นปุ่มมุมมน (`radius.sm`) ที่มีไอคอนของหมวด, ชื่อเมื่อเลือกหรือลากมาวาง (ไม่งั้นเป็น
  tooltip) และจำนวนที่ยังไม่อ่าน; แคบเกินก็ scroll แนวนอน; แท็บว่างบอก "Promotions is empty"; เลือกแท็บ → `Choice::Relisted`
  ของ selection (ข้อความที่เปิดคงเปิด); scroll จำต่อแท็บ
- **ย้ายเมลข้ามแท็บ** — ลากแถวไปวางบนแท็บหมวด (`takes`) หรือคลิกขวา › Move to Tab ▸ (`reader/sorting`: เฉพาะเมลใน Inbox
  และเมื่อมีแท็บ; หมวดที่ทุกข้อความอยู่มีเครื่องหมายถูก) → `MessageListHost::sort` / `MailIntent` `Sort`
- **ไปหาเมล** — ทุกทาง (notification, แชต) ผ่าน `App::go_to`: ไปที่ scope ก่อน แล้ว `message_list::reveal(host, message)` เลือกแท็บใน
  scope นั้น แถวของมันจึงขึ้นใน list; scope ที่เปิดอยู่ใช้ต่อได้เมื่อ `message_list::lists` บอกว่ามีเมลนั้นหรือแถวของ conversation มันจริง ไม่ใช่แค่ขึ้นเพราะกำลังค้น.
  เมลที่ไม่อยู่ใน list เองแต่ conversation ของมันอยู่ → แท็บที่เปิดค้างไว้อยู่ต่อถ้ามีแถวของ conversation นั้น ไม่งั้นไปแท็บของเมลใหม่สุดของมัน.
  เมลที่เปิดอยู่แล้วถูกเลือกซ้ำ → page ที่ย่อไว้กลับมา
- ยังไม่ทำ: ย้ายแท็บไม่เปลี่ยน label `CATEGORY_*` บน Gmail, ไม่มีหน้าดูหรือลืม
  ผู้ส่งที่จัดไว้, badge ของ sidebar / Dock นับทั้ง inbox

## เลือกเมล (`ore_core::selection`, `message-list`, `reader/several`, `reader/menu`)

แถวที่เลือกเป็น state machine ใน `ore-core` (ไม่รู้จัก UI): `Selection` = `None` | `Closed(id)` (ไม่มีอะไรเลือก แต่จำที่ของ
ข้อความที่เพิ่งปิด) | `One(id)` (เปิดใน reader) | `Several { messages, anchor, focus }`; `step(&mut Selection, Event, rows) -> Effect` อ่าน event เทียบกับแถวที่ list แสดง
(`message_list::rows`) แบบ list ของระบบ

- **Event** — `Choose` (คลิก) · `Toggle` (⌘-คลิก: เพิ่มหรือเอาออก แล้วเป็น anchor) · `ExtendTo` (⇧-คลิก: วาดช่วงจาก anchor
  ใหม่แทนช่วงเดิม แต่คงแถวที่ ⌘ เลือกไว้) · `Step(±1)` (↑/↓; จากหลายแถวไปใต้แถวล่างสุดหรือเหนือแถวบนสุด) · `ExtendBy(±1)`
  (⇧↑/⇧↓ ขยับปลายช่วง) · `All` (⌘A) · `These` (undo เลือกสิ่งที่เอาคืนมา) · `Changed { fallback }` (หลังการเปลี่ยน: ทิ้งที่ออกจาก
  list ไม่เหลือก็ไป fallback) · `Relisted` (list แสดงชุดใหม่ เช่นค้นหา: หลายแถวเหลือเฉพาะที่แสดง แต่ข้อความที่เปิดคงเปิด) ·
  `Close` (Escape: ปิดข้อความที่เปิด หรือปล่อยหลายแถวโดยจำปลายช่วงที่ ⇧ วาดล่าสุด) · `Clear` (เปิด scope อื่น)
- **คีย์ของ Gmail ที่ check แถวโดยไม่เปิด** — `Check` (x: แถวที่ keyboard อยู่เข้าหรือออก, ข้อความที่เปิดเป็นอันแรก; เอาอันสุดท้ายออก →
  `Closed` ที่แถวนั้น) · `Cursor(±1)` (j/k: ขณะ `Several` ขยับ `focus` โดยคงที่ check ไว้ ไม่งั้นเป็น `Step`) · `Pick(ids)` (* ตามด้วย
  a/n/r/u/s/t: check เฉพาะ id ที่ list แสดง ไม่มีเลย → `Closed`); สามอย่างนี้เป็น `Several` ได้แม้มีอันเดียว และ `listed` (Relisted,
  Changed) ก็คง `Several` ที่เหลืออันเดียวไว้ ไม่เปิด (และ mark read) เพราะ list เปลี่ยน; `Selection::cursor` = แถวที่ keyboard อยู่ขณะ
  `Several` ซึ่ง list ขีดขอบ 1 pt (`row.rs`, `CURSOR_OUTLINE`); `message_list::{check, move_on, open, pick}` (`checking.rs`)
- **ที่ที่ปิดไว้** — `Closed(id)` เป็นสถานะของตัวเอง ไม่ใช่ `None` + `Option`: ไม่มีอะไรเลือก (`is_empty`, `open`, `contains`
  ตอบแบบ `None`, reader ไม่แสดง) แต่ ↑/↓ ไปต่อจากที่นั้นเหมือนข้อความยังเปิด (⇧↑/⇧↓ เริ่มช่วงใหม่ที่แถวถัดไป), ⌘-คลิกข้อความที่เปิด
  ก็ปิดแบบเดียวกัน; `Changed` คงที่ไว้ถ้าแถวยังอยู่ ไม่งั้นย้ายไป fallback (ยังปิดอยู่ ไม่เปิดให้เอง), `Clear` ลืมมัน
- **Effect** — `None` (ข้อความชุดเดิม แม้ anchor หรือ focus ขยับ) | `Left` | `Opened(id)`; `App::choose_quietly`
  (`app/choosing`) เป็นที่เดียวที่รัน `step`: `Left` → `Reader::leave`, `Opened` → `Reader::open(Arrival::between(…))`;
  `App::choose` ใช้มันแล้ว mark read เมลที่เปิด — undo ใช้ `choose_quietly` จึงไม่ mark read, ⌘-คลิกข้อความที่สองไม่เปิด
  อะไร (`Left`) จึงไม่ mark read
- **fallback** — `Selection::fallback(rows)`: แถวแรกที่ไม่ได้เลือกใต้แถวที่เลือกตัวล่างสุด ไม่มีก็แถวใกล้สุดด้านบน;
  `perform` หาไว้ก่อน apply แล้วส่ง `Changed { fallback }` — archive หลายข้อความแล้วแถวใต้มันเปิดต่อ; ถ้า list ยังแสดงที่เหลือของ
  conversation ที่เปิด (ทิ้งข้อความที่เปิดฉบับเดียวจาก ⋮ ของมัน) แถวนั้นเปิดต่อแทน (`message_list::row_of`)
- **ไม่มีอะไรเลือก** — `reader::view` คืน `None` (ไม่มีหน้า "No message selected") และ pane `Page` แสดง **overview** แทน (ดู
  Overview). pane ของ list ไม่ขยับเมื่อเลือกหรือเลิกเลือก (Escape, ⌘-คลิกข้อความที่เปิด, เปิด scope อื่น, ข้อความสุดท้ายออกจาก list)
  และคง scroll กับ focus ของช่องค้นหา; reader ขึ้นทันที ส่วน overview จางกลับเข้ามา (`Transition::opacity`). scene: `browsing`,
  test ใน `shell/view/tests.rs`
- **list** — listbox `multiselectable` แถวเป็น option ที่ `checked`; `virtual_selected_row` ตาม `Selection::focus` (ข้อความที่เปิด
  หรือปลายช่วงที่ ⇧ วาดล่าสุด) จึงเลื่อนมาให้เห็นเสมอ; ⌘A ของหน้าต่างเลือกทุกแถว เว้นแต่ช่องพิมพ์หรือข้อความที่ลากเลือกใช้มันอยู่
- **หลายข้อความ (`reader/several`)** — reader แสดงกองการ์ด (ใหม่สุดบน อีกไม่เกินสองแผ่นข้างใต้), "N messages selected"
  และปุ่มหลักสองแถว (ทางเข้าหรือกลับ + Trash หรือลบถาวร / Read + Flag) ที่ reader แคบสุดก็พอดี; แถบของ pane มีครบรวม Move to…
- **context menu (`reader/menu`)** — คลิกขวา, ⌃-คลิก หรือปุ่ม Menu บนแถว → `MessageListHost::open_menu` → `reader::open_menu`:
  ทำกับทุกข้อความที่เลือกถ้าแถวนั้นถูกเลือกอยู่ ไม่งั้นทำกับแถวนั้นแถวเดียว (`Selection::menu_targets`) โดยไม่เปลี่ยนสิ่งที่เลือก
  — ข้อความที่เปิดยังเปิด เมลที่ยังไม่อ่านก็ยังไม่อ่าน; แถวที่เมนูทำกับมันมีกรอบ (`Reader::menu_messages`); รายการเหมือนแถบของ reader
  (filing, Move to ▸ เป็น submenu, Read, Flag) พร้อมคีย์ของมัน, Move to Tab ▸ เมื่อทุกข้อความอยู่ใน Inbox (ดู แท็บของ Inbox); เมนูวางที่จุดที่กด ไม่มี trigger ของตัวเอง ปิดแล้ว focus
  กลับไปที่เดิม ไม่ตกไปที่ช่องค้นหา

## หน้าต่าง: แท็บและ pane (`features/workspace`, `app/workspace`, `ore_ui::panes`)

หน้าต่างเป็นแท็บแบบ browser แต่ละแท็บเป็นแถวของ **pane** ข้างกัน: list + reader, reader + ผู้ช่วย, เมล + ปฏิทิน. feature ของ workspace
รู้ว่า pane แสดงอะไร (`Shows`) ไม่รู้ว่าแสดงอย่างไร: app วาดให้ (`WorkspaceHost::body`, `tools`, `face`) จาก feature ที่เป็นเจ้าของ

- **`Shows`** — `List` | `Page` (ข้อความที่เปิด หรือ overview เมื่อไม่มี) | `Chat` (ผู้ช่วย) | `Calendar`. แท็บหนึ่งมีอย่างละหนึ่ง.
  แต่ละอย่างบอกความกว้างต่ำสุด (`least`: list 280, ผู้ช่วย 320, หน้า 360, ปฏิทิน 560) และส่วนแบ่งตอนเปิด; list เปิดก่อนสุด หน้าถัดมา
  ที่เหลือตามลำดับที่เปิด
- **`Workspace` (model)** — แท็บไม่เคยว่าง: เปิดมาเป็น list ข้างหน้า (`MAIL`) และเมื่อ pane สุดท้ายปิดก็เป็นอย่างนั้นอีก; `open` / `close` /
  `minimize` (อันสุดท้ายที่เปิดอยู่ย่อไม่ได้) / `move_pane` / `share`. แต่ละ pane จำว่าถูกใช้ล่าสุดเมื่อไร: `Tab::focused()` คือ pane
  ที่คีย์และเมนูทำกับมัน
- **`Place`** — ที่ที่ผู้ใช้อยู่ในเมลของแท็บ (scope, คำค้น, สิ่งที่เลือก). app ถือของแท็บที่แสดง แท็บอื่นถือของตัวเองไว้;
  `App::show_tab` เก็บที่เดิมไว้กับแท็บที่ออก แล้ว `App::arrive` รับที่ของแท็บใหม่ เท่าที่ยังมีอยู่ (mailbox ที่หายไปแล้ว → All Inboxes,
  เมลที่หายไปแล้ว → ไม่เลือกอะไร)
- **แท็บใหม่** — ปุ่ม + หรือ ⌘T: All Inboxes กับ overview (`App::new_tab`); Open in New Tab ในเมนูของแถวเปิด conversation นั้นเป็นหน้าเดียว
  ในแท็บของมันเอง (`App::open_in_tab`). composer ไม่อยู่ในแท็บไหน: dock ลอยเหนือ pane ไม่ว่าแท็บไหนแสดง
- **`Fit`** — หน้าต่างแคบไม่บีบ pane ต่ำกว่า `least`: อันที่ใช้ล่าสุดแสดงเสมอ อันก่อนหน้าแสดงเท่าที่มีที่ ที่เหลือรอเป็น pill ในแถบบน
  เหมือนอันที่ผู้ใช้ย่อเอง และกลับมาเองเมื่อมีที่; sidebar พับก่อน pane เสมอ และข้างผู้ช่วยพับก่อนหน้าจะแคบกว่า 480
  (`shell/room` `PAGE_BESIDE`)
- **ครึ่ง (`App::half`)** — สิ่งที่คีย์ เมนู sidebar และ switch Mail | Calendar พูดถึง ได้จาก pane ไม่ใช่ state ของตัวเอง: ปฏิทินเมื่อผู้ใช้อยู่
  ในมัน หรือเมื่อแท็บมีปฏิทินโดยไม่มีเมล ไม่งั้นเป็นเมล. `show_half` ไปที่ที่มีอยู่แล้ว (แท็บนี้ก่อน แล้วแท็บอื่น) ไม่มีจึงเปิดแท็บใหม่;
  เมื่อปิดแท็บเปิด pane ของครึ่งนั้นข้างสิ่งที่แท็บเดียวมีแทน
- **ไม่ใช้แท็บ (`Choices::window_tabs`, key `window.use-tabs`, ค่าตั้งต้นเปิด)** — ปิดแล้วหน้าต่างมีแท็บเดียวเสมอ: ตอนเปิด Ore
  และตอนปิด แท็บที่แสดงอยู่คงไว้ ที่เหลือปิด (`App::keep_to_one_tab` → `Workspace::close_others`); `App::open_tab` ไม่เปิดแท็บ,
  แถบบนไม่มี strip, เมนู bar ไม่มี New Tab / Next Tab / Previous Tab, เมนูของแถวไม่มี Open in New Tab
  (`ReaderHost::has_tabs`) และ Shortcuts ไม่มีกลุ่ม Tabs
- **เมนูของ strip** — คลิกขวาที่ไหนก็ได้บน strip (แท็บหรือที่ว่างถัดจากแท็บ): New Tab และ Turn Off Tabs… ซึ่งไม่ปิดเอง
  แต่เปิด Settings › General ที่สวิตช์ Tabs (`WorkspaceHost::show_tabs_setting` → `settings::open_at(Spot::WindowTabs)`) ให้ผู้ใช้ปิดเอง
  จะได้รู้ว่าเปิดกลับมาได้ที่ไหน; แถวนั้นมีเส้นขอบ `border_focus` (`ore_ui::settings::marked`) และเลื่อนมาให้เห็น
  (`Tx::scroll_into_view`) จนผู้ใช้ออกจากหน้านั้น
- **กรอบ (`frame`)** — pane เดียวในแท็บวางบนหน้าต่างเลยแบบหน้าใน browser; หลายอันแบบ Separate มีกรอบ (`surface::pane`) ห่างกัน
  `GAP`, แบบ Joined ไม่มีกรอบ ติดกันคั่นด้วยเส้น (`Seam::Line`, จับลากได้กว้างเท่าช่องว่าง) และชนขอบหน้าต่าง; ทุกอันอยู่ใต้แถบของตัวเอง: ที่จับ
  (ลากผ่านเพื่อนบ้านเพื่อสลับที่, assistive technology ย้ายได้ทีละที่), ชื่อ, ของที่ feature วาง, ย่อ, ปิด. ปุ่มคงความกว้างเสมอ ชื่อถูกตัดก่อน;
  อันเดียวที่เห็นแต่ไม่ใช่อันเดียวของแท็บ (อันอื่นย่ออยู่หรือรอที่) ยังมีปิด และย่อเมื่อมีอันอื่นให้แสดงแทน. แถบบอกชื่อ (`Face::named`)
  เฉพาะเมื่อหน้าข้างใต้ไม่ได้บอกเอง: reader และปฏิทินมีหัวของมันอยู่แล้ว
- **แท็บ (`strip`)** — กว้างเท่ากันทุกอัน (`TAB` 256 pt พอให้อ่านหัวเรื่องส่วนใหญ่ได้ครบ) จนแถบเต็มแล้วแคบลงพร้อมกัน: ชื่อเปลี่ยนตามที่แท็บไป แท็บจึงไม่ขยับใต้ pointer
- **pane ที่ใช้อยู่** — กดที่ไหนก็ได้ในมัน หรือคีย์บอร์ดเข้ามาในมัน (Tab) ทำให้มันเป็นอันที่คีย์ทำกับ. คีย์และเมนูที่ทำกับข้อความทำเฉพาะเมื่อ
  *มองเห็น* ข้อความนั้น (`App::shows_mail`)
- **`ore_ui::panes::Panes`** — pane กี่อันก็ได้ข้างกัน ไม่รู้ว่าข้างในคืออะไร: ช่องว่าง `GAP` 8 pt ระหว่างสองอันลากแบ่งความกว้างของ
  คู่นั้นใหม่ (role `separator`, step ได้), `Carry` คือ pane ที่กำลังถูกลากและเพื่อนบ้านที่หลบให้; ที่แคบกว่า `least` รวมกัน แบ่งตาม
  สัดส่วนของ `least`; ชี้ที่ช่องว่างแล้วมีที่จับโผล่. pane ที่มาเพิ่มข้างอันอื่น (`Pane::joined`) เข้ามาพร้อมขอบของเพื่อนบ้าน จากขอบของที่ที่มันอยู่ ไม่เคยทับกัน; pane ที่มากับแท็บ
  อยู่ตรงนั้นเลยเมื่อเปิดแท็บ
- **Add Pane (`add`)** — ปุ่มเงียบบนแถบบน เมนูของสิ่งที่แท็บยังไม่มี: Message List, Message, Assistant (เมื่อมีผู้ช่วย), Calendar; จางเมื่อมีครบแล้ว
- **เก็บข้ามการเปิด (`app/workspace/kept`)** — `KeptWorkspace` ใน `window.tabs` เขียนตอนปิด: pane (ชื่อคงที่, ส่วนแบ่ง, ย่ออยู่ไหม),
  scope และข้อความที่เปิดของแต่ละแท็บ; ชื่อที่ไม่รู้จักถูกข้าม และเมลที่ไม่มีในไฟล์แล้วถูกทิ้งพอเมลโหลดเสร็จ (`Workspace::let_go`)
- test: `features/workspace` (model, fit, หน้าต่าง headless), `ore_ui` `panes/tests.rs`, `app/workspace/tests.rs`,
  `shell/{room,view,keys}/tests.rs`; scene `new-tab`, `tabs-menu`, `settings-tabs`, `without-tabs`, `side-by-side`, `minimized`,
  `assistant-chat`

## Overview (`ore_core::glance`, `features/overview`)

pane `Page` ตอนยังไม่เลือกเมล: แทนหน้าว่าง มันสรุป scope ที่เปิดอยู่และชี้เข้าไปใน list — ไม่ซ่อนและไม่เรียงเมลใหม่ list ข้าง ๆ
ยังแสดงทุกข้อความ

- **`Glance` (ore-core, ล้วน)** — `Glance::of(store, scope, days)` นับจากสิ่งที่ `messages_in(scope)` แสดง: `total`, `unread`,
  `flagged`, `with_files`, `by_day` (เมลต่อวันของ `DAYS` = 7 วัน: `days` คือเที่ยงคืนที่เริ่มแต่ละวัน ผู้เรียกให้มาเพราะ core ไม่อ่าน
  นาฬิกาหรือ zone), `writers` (`Writer { newest, unread }`: ผู้ส่งของเมล unread คนละหนึ่ง รู้จักด้วยฉบับใหม่สุด เทียบ address ด้วย
  `same_email`), `waiting` / `kept` / `carrying` (id ของ unread / flagged / มีไฟล์ ใหม่สุดก่อนตาม list); `today()`, `this_week()`,
  `is_caught_up()`; test ใน `glance/tests.rs`
- **`Overview` (state ของ feature)** — `Selector<Glance>` ที่ key ด้วย `(scope, revision(), days)`: นับครั้งเดียวต่อการเปลี่ยนของ
  store, scope หรือวัน ไม่ว่าหน้าจะถามกี่ส่วน (`overview::glance(host)`)
- **หน้า (`overview::view`)** — คอลัมน์กว้างไม่เกิน `MEASURE` (832 pt) กลาง pane เลื่อนได้: วันที่ (eyebrow) + "Good morning, {ชื่อแรก
  ของ account แรก}"; **hero** (`overview-hero`: ตัวเลข unread ขนาด hero สี `signal` + "from N people" หรือ "All caught up",
  กราฟแท่ง 7 วัน `overview-week` (role `img` อ่านออกเป็นประโยคเดียว; วันนี้เป็นสี `signal`, วันที่ไม่มีเมลเป็นจุด), แล้วตัวนับ Today ·
  Flagged · With files · Messages); **Waiting on you** (`overview-people`: การ์ดต่อคน `overview-person-{id}` บนสี `tint_of` ของคนนั้น (สีเรียบระดับเดียว 14 % ทับ `layer_01`),
  face `LARGE` มีวงแหวน, จำนวนเมื่อมากกว่าหนึ่ง, เรื่องของฉบับใหม่สุด — แถบเลื่อนแนวนอน ไม่เกิน 12 คน); **Flagged**
  (`overview-kept-{id}`) ข้าง **Recent files** (`overview-file-{id}`: tile นามสกุลไฟล์บนสี `tint_of(extension)`) อย่างละไม่เกิน 4 —
  สอง list ข้างกันเมื่อกว้างพอ (`LIST_LEAST` 288 ต่ออัน) ไม่งั้นซ้อนกัน; ส่วนไหนไม่มีของก็ไม่แสดง
- **กด** — การ์ดหรือแถวไหนก็ `OverviewHost::open(id)` = `App::choose(Event::Choose(id))` เหมือนกดแถวใน list (mark read, reader
  ขึ้นแทน overview); `overview::faces(host)` บอก address ของ face ที่แสดง ให้ `app/avatars` เตรียม logo (ตอนไม่มีเมลเปิดแทนของ
  reader)
- test ใน `features/overview/src/tests.rs` (headless: ตัวเลขตรงกับ sidebar, caught up, ตัวนับ, กราฟที่อ่านออก, กดแล้วเปิด, layout
  ที่ 360–1400 pt) และ `shell/view/tests.rs` (overview ใน pane, list ไม่ขยับเมื่อสลับกับ reader)

## จัดการเมล (`reader/triage`)

ปุ่มบนแถบของ pane (toolbar, `reader/toolbar`: cluster file แล้ว mark ทางซ้าย, ทางขวาคือการอ่าน — Thread/Chat แล้ว
Summarize, Translate และ More (⋯) ที่มี Mark Important, Mute, Expand/Collapse All, Copy as Markdown, Print All) และคีย์เดี่ยวเรียก `reader::run(host, Command, tx)` ตัวเดียวกันกับข้อความที่เลือกทั้งหมด คีย์จึงทำสิ่งเดียวกับปุ่ม
เสมอ (tooltip บอกคีย์); context menu เรียก `run_on` กับข้อความของมัน

- **Toolbar พอดีห้อง (`reader/toolbar`)** — `Offered` (สิ่งที่มีให้สำหรับข้อความที่เลือก) + `folding(offered, tool, room, kept)`
  (ล้วน): วัดห้องของ toolbar (`reader-actions`) กับความกว้างปุ่ม (`reader-read`) จาก layout ครั้งก่อน แล้วพับเข้า More ทีละอัน
  ตาม `Tool::FOLDING` (View → Translate → Summarize → Label as → Move to → Snooze) จนพอดี; file, mark และ More ไม่พับ; ก่อน
  layout ครั้งแรกไม่พับอะไร. ปุ่มที่เมนูเปิดอยู่ (`kept`) ไม่พับ: คีย์ `v`/`l`/`b` ขณะปุ่มถูกพับจึงพาปุ่มกลับมาให้เมนูเปิดใต้มัน
  แล้วพับอีกเมื่อเมนูปิด. More เป็น `MessagesMenu` แบบ `Opened::Toolbar` บนข้อความที่เลือก (submenu ของ Move/Label/Snooze
  ที่พับใช้ state เดียวกับ context menu)

- **`Command`** — Archive, Junk, Trash, MoveToInbox, MarkRead, ToggleFlag, MoveTo, DeleteForever; `outcome` (ล้วน) ตัดสินว่า
  จบเป็น `Apply(MailIntent)` | `Ask(Asking)` | `Nothing` ตามที่ที่ทุกข้อความอยู่ (`discarded`: ทุกอันอยู่ Trash หรือทุกอันอยู่ Junk
  — ปนกันหรือมีอันที่เก็บไว้ได้ทางเข้าแบบเมลปกติ): Junk ใน Junk คือกลับ Inbox, Trash ใน Trash คือถามก่อนลบถาวร; Read ถ้ามีอัน
  ไหนยังไม่อ่าน, Flag ถ้ามีแถวไหนยังไม่แสดงธง (แถวแสดงธงเมื่อฉบับไหนของ conversation มี); ทั้งหมดเป็น `MailIntent` เดียว undo
  ทีเดียว ส่งให้ `ReaderHost::apply_to_rows` ซึ่งขยายไปใน conversation เท่าที่สิ่งที่ทำไป (`MailStore::reach`) หรือจากเมนูของข้อความเดียว
  `ReaderHost::apply` เฉพาะที่ระบุ (`Extent::{Rows, Messages}`); `reader::ask` เปิดคำถามหรือเมนูโดยไม่ทำอะไร (scene `move-to`,
  `delete-forever` ไม่มี `Tx`)
- **แถบ** — เมลปกติ: Archive · Junk · Trash · Move to…; ใน Junk: Not Junk · Trash · Delete Forever…; ใน Trash:
  Move to Inbox · Delete Forever…; แล้วตามด้วย Read/Unread · Flag
- **`Asking`** — สิ่งที่ reader รอคำตอบ: `OpenLink` | `OpenFile` | `FileMenu` | `MoveTo` | `LabelAs` | `Snooze` | `DeleteForever(ids)` |
  `Menu` ทีละอย่าง overlay จึงไม่ซ้อนกัน; เมนู Move to…, Label as… และ Snooze ของแถบไม่ถือ id: มันเป็นของสิ่งที่เลือกอยู่ และขยายไปทั้ง
  conversation เมื่อเลือกคำตอบแล้ว;
  ระหว่างถาม คีย์เดี่ยวของหน้าต่างไม่ทำงาน (rune ส่งคีย์ที่ modal ไม่ได้ใช้ขึ้นไปถึง `on_key`); คำถามเป็นเรื่องของสิ่งที่ reader
  แสดง จึงจบเมื่อสิ่งที่เลือกเปลี่ยน — `App::choose` เรียก `Reader::leave`
- **Move to…** — rune-kit `Menu` ของ mailbox ที่รับเมลที่ย้ายมา (`MailboxRole::takes_moved_mail`: ไม่ใช่ All Mail, Flagged,
  Important, Drafts, Sent) ใน account เดียวกับทุกข้อความ และไม่ใช่ที่ที่ทุกข้อความอยู่แล้ว (`MailStore::move_targets`; ข้าม account
  ก็ย้ายไม่ได้) เรียงและเยื้องแบบ sidebar; store ก็ปฏิเสธ `Move` ไปที่อื่น (`StoreError::NotMovedInto`); บัญชี label: ย้ายออกจาก
  label ที่เปิดอยู่ด้วย (`Move { from }`) เว้นแต่ Sent และ Drafts ซึ่ง server ไม่เคยเอาออก (`MailboxRole::lets_mail_out`)
- **Label as… (`reader/labeling`)** — แบบ Gmail (l, ปุ่ม tag บนแถบถัดจาก Move to…, submenu "Label as" ใน context menu, เมนู
  Message): `MailStore::labels_for(messages)` = label ที่ผู้ใช้สร้าง (`MailboxRole::Custom`) ของ account เดียวที่ใช้ label พร้อม
  `Labeled { Every, Some, No }` — Every มีเครื่องหมายถูก, Some บอก "On some"; เลือกแล้ว `labeling::toggled` เป็น `Action::Labels` เดียว
  (ทุกอันมีแล้ว → เอาออก ไม่งั้นติดให้ทุกอัน) ไม่ย้ายเมล undo ได้; account แบบ folder ไม่มีเมนูนี้. context menu เปิด submenu ทีละอัน
  (`MessagesMenu::submenu: Option<Submenu>`). แถวใน list แสดง label ที่เมลติด (`MailStore::labels_of`) เป็น chip เงียบ ๆ (ขอบ
  `border_muted`, ไม่มีสี — สีเป็นของคนและชนิดไฟล์) ก่อนหัวเรื่องไม่เกิน `MOST_CHIPS` (2) ยกเว้น label ที่ list แสดงอยู่ และชื่อของแถวบอก
  "labelled …"
- **สำเนาของข้อความเดียวกัน (`store/copies.rs`, `Copies`)** — ข้อความเดียวอาจมีหลายฉบับใน account เดียว: ส่งถึงผู้ใช้และถึง
  list ที่เขาเป็นสมาชิก (เช่น Google Groups) มันมาตรงจากผู้ส่งหนึ่งฉบับ และมาจาก list อีกฉบับ (Message-ID เดียวกัน, มี `List-Id`,
  footer ของ list และ `List-Unsubscribe`); ส่งถึงตัวเองใน account แบบ folder มันอยู่ทั้งใน Sent และ Inbox. Gmail เก็บฉบับแรกและทิ้ง
  ที่เหลือ แต่ server ที่เก็บทุกฉบับ (iCloud) มีครบ และแต่ละฉบับเป็น `Message` ของตัวเองที่นี่เหมือนบน server (file และ mark แยกกัน).
  สำเนาคือข้อความใน conversation เดียวกัน Message-ID เดียวกัน **และผู้เขียนเดียวกัน** (`same_author`) — Message-ID เป็นคำของผู้ส่งและ
  เปิดเผย ข้อความที่แค่อ้าง Message-ID จึงไม่ซ่อนข้อความของผู้เขียนอื่น. ผู้เขียนเดียวกันคือ From ตรงกัน หรือฉบับหนึ่งมาทาง list
  (มี `List-Id`) ที่เขียนชื่อตัวเองทับผู้ส่งเพราะ DMARC (เช่น Google Groups: "X via Group") แล้วใส่ผู้เขียนไว้ใน Reply-To ตรงกับ From
  ของอีกฉบับ (`passed_on_for`). เทียบกับฉบับที่แสดงเท่านั้น และฉบับที่แสดงไม่ใช่ของ list เมื่อมีฉบับของผู้เขียนเอง ฉบับที่แค่อ้างว่ามา
  ทาง list จึงซ่อนได้แค่ตัวเอง. list ที่ใส่ผู้เขียนไว้แค่ `X-Original-From` (Reply-To เป็น group) ยังแยกกัน: Ore ยังไม่เก็บ header นั้น.
  `MailStore::by_copies` จัดกลุ่ม และเลือกฉบับที่แสดง (`Copies::shown`): ฉบับที่ผู้ส่งเขียนก่อนฉบับที่ list ส่งต่อ แล้วฉบับที่มาก่อน.
  `conversation` แสดงข้อความละครั้ง (ฉบับที่เปิดอยู่แสดงตัวเองแทนฉบับอื่นของมัน), `gathered.count` นับข้อความ ไม่ใช่สำเนา,
  แถวของ `gather` / `gather_by_message` ใช้ฉบับที่แสดงในบรรดาที่ list แสดง และยืนแทนทุกสำเนาที่ list แสดง; `conversation_at`
  และ mark รวมทุกสำเนา เปิดแถวจึงอ่านทุกฉบับ (`App::mark_read` ใช้ `message_list::marked_together`). เช็กว่าข้อความอยู่ใน
  conversation ที่เปิดไหมใช้ `MailStore::is_in_conversation` (นับสำเนาที่ไม่ได้แสดงด้วย). ตัวเลขไม่อ่านแบบนับข้อความยังนับสำเนา.
- **List แบบ conversation (`MailStore::gather` → `Gathering`, `conversation_at`, `gathered`)** — แบบ Gmail และเปิด
  เป็นค่าเริ่มต้น (Settings › Reading › Group into conversations, `Choices::group_conversations`, pref
  `reading.group-conversations`): `message_list::rows` (cache เป็น `Gathering`) ยุบรายการ (ของ scope หรือผลค้น) เหลือแถวละ
  conversation โดยใช้ข้อความใหม่สุดของมันเป็น id ของแถว. แถวหนึ่ง "ยืน" แทนข้อความของ conversation **ที่ list แสดง**
  (`Gathering::stood_for`; ข้อความของ conversation ที่ไม่อยู่ใน list แต่เปิดจากแถวนั้น เช่นที่อ้างถึง ก็ยืนแทนแถวเดียวกัน) —
  Archive / Snooze แถวใน Inbox จึงไม่ย้าย reply ของผู้ใช้ใน Sent หรือ draft ใน Drafts. ทุกอย่างที่ทำกับแถว
  (triage ของ reader ผ่าน `ReaderHost::stood_for`, context menu, ปุ่มของแถว, การลาก) ขยายด้วย `message_list::stood_for` ก่อน
  แล้วไปต่อใน conversation เท่าที่ `MailStore::reach` บอก.
  สิ่งที่แถวบอกและสิ่งที่ reader อ่านคือทั้ง conversation ที่อยู่ที่เดียวกับมัน (`conversation_at`: เก็บไว้ด้วยกัน
  หรือถูกทิ้งไปที่เดียวกัน — แถวใน Inbox ไม่ไปแตะที่อยู่ใน Trash และกลับกัน): `Gist` บอกคนที่เขียน (`gathered`: "me" แทนผู้ใช้)
  จำนวนข้อความ ไม่อ่าน/ธง/ไฟล์ถ้าอันใดอันหนึ่งเป็น; ธงของ conversation ปักที่ข้อความใหม่สุดและเอาออกจากทุกอัน. เปิดแถว = อ่านทุก
  ข้อความของ `conversation_at`. selection เก็บ message ที่เลือกจริง (เช่นข้อความที่ผู้ช่วยอ้างถึง) และ
  `message_list::chosen_rows` ให้ `selection::step` เห็นแถวเป็นข้อความที่เลือกของ conversation นั้น — reply ใหม่ที่มาแทนแถว
  จึงไม่ปิด conversation ที่เปิดอยู่; สิ่งที่ pointer ทำกับแถว (⌘-คลิก, face, เมนู, การลาก) ก็แปลงเป็นข้อความที่เลือกนั้นก่อน
  (`as_chosen`) และ `* u/r/s/t` ถามสิ่งที่แถวแสดง (`Gist`). ตัวเลขไม่อ่านของหัว list และ sidebar นับ conversation แบบ Gmail
  (`MailStore::unread_conversations`: `Index` เก็บ conversation ที่มีเมลไม่อ่านต่อ mailbox; conversation ที่ถูกเมลใหม่เชื่อมรวมกัน
  ถูกนับใหม่ตอน insert; `SidebarHost::conversations`), notice นับ conversation ("Archived 2 conversations", `notices::Counted`),
  และ `Gathering::shows` ให้ `App::scope_showing` เห็นข้อความเก่าของ conversation ใน list (เปิดจาก notification ไม่เปลี่ยน scope).
  ไอคอนของแอปและ Overview ยังนับเป็นข้อความ. Mark as Read / Unread ของแถว (แถบของ reader, เมนู, ปุ่มของแถว, คีย์) ทำกับทั้ง conversation
  ที่อยู่ที่เดียวกับแถว (`Gathering::marked_together`, `ReaderHost::whole_rows`) เพราะแถวอ่านว่าไม่อ่านจากทั้งหมดนั้น; Important
  ก็เช่นกัน (ตัวบอกของแถว ของหัวเรื่องใน reader และปุ่ม: important ถ้ามีฉบับไหน important, Not Important เอาออกจากทุกฉบับ) —
  ใน label ที่ reply ไม่ได้ติด label เดียวกัน ปุ่มจึงไม่เงียบ. Archive, Move to…, Snooze และ Mute ของแถวพาทั้ง conversation ออกจาก Inbox
  แบบ Gmail (`MailStore::reach` ที่ `App::perform_on_rows` เรียก ทางเดียวของแถว การลาก และปุ่มของ notification: ข้อความของแถว
  และฉบับของ conversation นั้นที่ยังอยู่ใน Inbox หรือ snooze ไว้ซึ่งจะกลับมา; Move รวมที่อยู่ใน mailbox ที่ย้ายออกด้วย) — archive จาก Sent
  หรือ label จึงไม่เงียบ, reply ของผู้ใช้ยังอยู่ใน Sent. Trash ทิ้งทั้ง conversation ที่อยู่ที่เดียวกับแถวแบบ Gmail รวม reply ใน Sent (ไม่เหลือ
  แถวใน Sent) ยกเว้น draft ที่ยังเขียนอยู่; Junk ก็ทั้ง conversation ยกเว้นที่ผู้ใช้เขียนเอง. ฉบับที่ Ore ยังไม่มีไปที่เดียวกันเมื่อ server
  ให้มา (ดู conversation ที่เหลือจาก server)
- **Schedule send (`composer/scheduling`, `Phase::Scheduled`, `MailStore::schedule`)** — แบบ Gmail ในเครื่อง: ปุ่มนาฬิกาข้าง Send
  เปิดเมนู Tomorrow morning (08:00) / Tomorrow afternoon (13:00) / Monday morning (08:00, ไม่แสดงถ้าพรุ่งนี้เป็นวันจันทร์) จาก
  `later::SendLater::offered(now, zone)` แต่ละอันบอกเวลา (`format::coming`) และ Pick Date & Time… (`Asking::PickTime` ถือ
  `DateTimeFieldState`; `Dock::when_mut` ให้ field แก้) ที่ไม่รับเวลาที่ผ่านไปแล้ว. เมลออกจาก Drafts ไป outbox เป็น `Scheduled { at }`
  (เก็บลง disk tag "scheduled"), ปิด Ore ไม่ส่ง (`Closing` ไม่แตะ) และเปิด Ore หลังเวลาแล้วส่งทันที; ตอนเริ่มส่ง (`Tick` หรือ
  Send Now) store ลงวันที่ stamp ใหม่เป็นเวลาที่ส่งจริง. notice "Scheduled for …" มี Undo / ⌘Z (`TakeBack` ได้ทั้ง Held และ
  Scheduled — `Phase::can_take_back`); `App::forget_sent` ปล่อย `Change::Send` ของเมลที่เลยจุดเอาคืนแล้วทุกทาง. Outbox แสดง
  "N Scheduled Messages" ท้ายสุด เรียงเวลาใกล้สุดก่อน พร้อม Sends …, Send Now, Edit, Discard…
- **เมลที่ตั้งเวลาส่งไว้บน server (`store/scheduled`, `reader/scheduled`, `app/scheduled`)** — ตั้งจากหน้า Gmail เอง ไม่ได้อยู่ใน
  outbox ของ Ore. Gmail ไม่มีเครื่องหมายของมันในเอกสารของ API หรือ IMAP จึงดูจากสิ่งที่เอกสารบอก: วันที่ของเมลคือเวลาที่มันจะไป
  และ Gmail ติด Sent ให้ทุกฉบับที่ส่งแล้ว, Drafts ให้ draft — `MailStore::scheduled_for(message, now)` = เมลจาก address ที่ account
  ส่งได้ ลงวันที่ข้างหน้า และไม่อยู่ใน Sent, Drafts, Inbox, Trash, Junk; เฉพาะ account ที่ใช้ label (ใน folder เมลที่ส่งแล้วย้ายไปไหนก็ได้).
  ไม่เก็บลง disk เพราะตามจากเมลเอง. reader บอก "Scheduled for …" แทนวันที่ (การ์ดและ bubble) และเมื่อเปิดขยายบอกว่ายังไม่ได้ส่ง
  และให้ไปแก้หรือยกเลิกใน Gmail (API ไม่มีทางยกเลิก); แถวใน list มีนาฬิกา (`message-{id}-scheduled`,
  `Gathered::scheduled` = ฉบับแรกที่จะไป). `App::follow_scheduled` ปลุกหน้าต่างตอนถึงเวลา (`next_scheduled` อ่านแค่หัวของ
  list เรียงใหม่สุดก่อนของแต่ละ account); ส่งแล้วเป็นอย่างไรมากับ sync ถัดไป
- **Snooze (`reader/snoozing`, `Action::Snooze`, `store/snoozing`)** — แบบ Gmail: เมนู Later today (18:00, เมื่ออีก ≥ 1 ชม.) /
  Tomorrow (08:00) / This weekend (เสาร์ 08:00, ไม่แสดงวันเสาร์-อาทิตย์) / Next week (จันทร์ 08:00) จาก `later::Snooze::offered`
  แต่ละอันบอกเวลา. เปิดได้จากปุ่มนาฬิกาบนแถบของ reader, คีย์ `b`, submenu ใน context menu และปุ่มนาฬิกาของแถว
  (`MessageListHost::open_snooze_menu` → `reader::open_snooze_menu`, เมนูเปิดใต้ปุ่ม). Snooze = Archive บน server + เวลาในเครื่อง
  (`MailStore::snoozes`); triage อื่นล้างเวลานั้น และ server บอกว่ามันกลับเข้า Inbox แล้ว (ย้ายจากที่อื่น) ก็ล้างเช่นกัน
  (`end_snooze_if_back` ใน `show_server_state`); Archive/Snooze ไม่แตะเมลของผู้ใช้ใน Sent/Drafts; Undo / ⌘Z คืนทั้งที่และเวลา
  (`Undo::snoozes`; เมลที่ย้ายไปที่อื่นแล้วอยู่ที่เดิม และเวลาก็คงอยู่). เมลที่ snooze อยู่ใน
  `Scope::Snoozed` (sidebar: Snoozed ใต้ Flagged). ถึงเวลา `App::poll_snoozes` (wake `SNOOZE_DUE`) เรียก
  `MailStore::wake_snoozed`: กลับ Inbox แบบยังไม่อ่าน; ปิด Ore ไว้ก็กลับทันทีที่เปิด. Trash/Junk ไม่มี Snooze
- **Important (`Action::MarkImportant`, `store/importance`, `triage::Command::MarkImportant`)** — แบบ Gmail: เมล important
  เมื่อมี label ที่ role เป็น `MailboxRole::Important` ของ account (`MailStore::importance` → `None` เมื่อ account ไม่มี เช่น IMAP folder);
  แถวในรายการมีตัวบอก (`message-{id}-important`, filled เมื่อ important, โผล่ตอนชี้เมื่อไม่) กดสลับได้ (`RowAct::ToggleImportant`:
  conversation important ถ้ามีฉบับไหน important), reader มีตัวบอกข้างหัวเรื่อง (`reader-important`), คีย์ `+` / `-`, เมนูของแถวและ
  เมนูบาร์. Server รู้เป็น label เปิดปิด; Undo / ⌘Z คืนได้. Demo: Work มี `[Gmail]/Important`
- **Mute (`Action::Mute`, `store/muting`, `triage::Command::Mute`)** — แบบ Gmail: Mute = Archive บน server + mute ในเครื่อง
  ที่เมลแต่ละฉบับ (conversation mute อยู่ถ้ามีฉบับไหน mute: `MailStore::is_muted`); Unmute ล้างทั้ง conversation และไม่ย้ายเมล;
  Undo / ⌘Z คืนทั้งที่และ mute รวมฉบับที่ถูกกันออกจาก Inbox ระหว่างนั้น (`let_muted_in`: ไม่มีฉบับไหนค้าง mute). เมลใหม่ของ conversation ที่ mute ใน Inbox (`ore_sync` เรียก `MailStore::keep_muted_out` หลัง
  `apply_changes`) ถูก mute และ archive ทันที ไม่นับเป็นเมลใหม่ (`Applied::arrived`) — ยกเว้นเมลที่ส่งถึงผู้ใช้คนเดียว (To เป็น
  address ของ account อย่างเดียว ไม่มี Cc) ซึ่งเข้า Inbox ตามปกติ. คีย์ `m`, เมนูของแถว และเมนูบาร์ (Mute / Unmute); หัวเรื่องใน
  reader มีรูประฆังขีดฆ่า (`reader-muted`). Trash/Junk ไม่มี Mute
- **Filters และ Block (`ore_core::filter`, `store/filtering`, `reader/blocking`, `settings/filters`)** — แบบ Gmail ต่อ account:
  `Account::filters` (`Filter { criteria: Criteria, actions: Actions }`) และ `Account::blocked` (address, ไม่สนตัวพิมพ์:
  `Account::blocks` / `blocking`), เปลี่ยนผ่าน `AccountEdit::{Filters, Blocked}` จึงไปดิสก์กับ record ของ account (V24:
  `account.filters` JSON ใน `ore-store/src/filters.rs`, `account.blocked` เป็น list; label เก็บเป็น `MailboxId`).
  `Criteria::query` = คำค้นของ field ต่าง ๆ (From/To/Subject ใส่ field ให้ทุกคำ, Has the words เป็นคำค้นเต็ม, Doesn't have
  ไม่เอาทีละคำ, Has attachment) — ว่างหมด = None (filter ต้องถามอะไรสักอย่าง); `Actions::taken(organization)` เรียง:
  Mark read → Star → label (Labels: `Action::Labels`, Folders: `Action::Move` ซึ่งออกจาก Inbox อยู่แล้ว) → Trash หรือ Archive.
  `ore_sync` เรียก `MailStore::apply_filters` หลัง `keep_muted_out`: เฉพาะเมลที่ *มาถึง* (`Applied::arrived`) ใน Inbox — การอ่าน
  ครั้งแรกหรืออ่านย้อนหลังไม่โดน (Gmail ใช้ filter กับเมลใหม่เท่านั้น); ผู้ส่งที่ถูก block → `MarkJunk`, ไม่งั้นรวม action ของทุก
  filter ที่เจอ (ใช้ preview แทน body); action ที่ทำไม่ได้ (label ที่หายไป) ข้าม; เมลที่ออกจาก Inbox หรือถูกอ่านแล้วไม่นับเป็นเมลใหม่.
  `filter_existing` = "Also apply" กับเมลของ account ที่มีอยู่ (ยกเว้น Trash/Junk) → `Notice::Done`. Reader: เมนู ⋮ ของเมลที่ไม่ใช่
  ของผู้ใช้เอง มี Filter Messages Like This (`ReaderHost::filter_like` → Settings เปิดหน้าของ account พร้อม filter ใหม่
  `Criteria::from(ผู้ส่ง)`, `Settings::new_filter`) และ Block / Unblock "ชื่อ" (`ReaderHost::block_sender` → `Notice::Done`); เมลจาก
  ผู้ที่ถูก block มีแถบเตือน (`reader-blocked-{id}`) พร้อม Unblock และ Move to Junk. Settings → Accounts → account: section Filters
  (แต่ละ filter: คำค้นสรุป + action, Edit / Delete, Create Filter…) และ Blocked Addresses (Unblock); dialog `settings-filter`
  (Find Mail: From, To, Subject, Has the Words, Doesn’t Have, Has attachment; Then: Skip the Inbox, Mark as read, Star it,
  Apply the Label / Move to Folder, Delete it; Also apply to matching mail already here) — ปุ่มกดได้เมื่อถามอะไรสักอย่างและทำอะไรสักอย่าง
- **Unsubscribe (`ore_core::Unsubscribe`, `reader/unsubscribing`, `app/unsubscribing`)** — แบบ Gmail: `ore-mime` อ่าน
  `List-Unsubscribe` (+ `List-Unsubscribe-Post`) ลง `Body::unsubscribe`; เลือก One-Click (RFC 8058: https + `List-Unsubscribe=One-Click`)
  → mailto → หน้าเว็บ; รับแค่ link ใน `<…>` ที่เป็น https/mailto. การ์ดที่เปิดอยู่มีปุ่ม Unsubscribe ข้างชื่อผู้ส่ง → dialog ถามก่อน
  (Cancel เป็น default) → `ReaderHost::unsubscribe_from`: One-Click POST บน worker `ore-unsubscribe` ผ่าน `Outside.http` (ไม่ block UI;
  ได้ → `Notice::Done` "Unsubscribed from X", ไม่ได้ → `Notice::Problem`), mailto → เข้า outbox จาก address ที่เมลถูกส่งถึง
  (`to` แรก, subject/body จาก link หรือ "Unsubscribe"), หน้าเว็บ → `open_link`
- **ปุ่มของแถว (`message-list/hover`)** — แบบ Gmail: ชี้ที่แถวแล้ว cluster (`surface::cluster`, ทึบ เพราะทับตัวหนังสือ) โผล่ที่ปลายบรรทัดล่าง
  (`group_opacity` ใต้ `hover_group_pointer` ของแถว) มี Archive / Move to Trash (ใน Junk: Not Junk; ใน Trash: Move to Inbox,
  Delete Forever…) และ Mark as Read/Unread; ธงบนบรรทัดบนกดสลับได้ (ปักแล้วเห็นเสมอเป็นสี `signal`, ยังไม่ปักโผล่เมื่อชี้).
  ทุกปุ่มทำกับแถวนั้นแถวเดียว ไม่แตะสิ่งที่เลือก: `MessageListHost::act(row, RowAct)` → app แปลงเป็น `reader::Command` แล้ว
  `reader::run_on` (feature ไม่พึ่งกัน). กด face = checkbox (`selection::Event::Check(row)`, x ส่งแถวที่คีย์บอร์ดอยู่):
  ชี้แล้วเห็นเครื่องหมายถูกทับ face, แถวที่เช็กอยู่ (เลือกโดยไม่มีอันไหนเปิด) แสดงวงกลม `bg_accent` (หมึก) กับเครื่องหมายถูกสี `knob_on` แทน face.
  ปุ่มเหล่านี้ไม่เป็น Tab stop เพราะคีย์และ context menu ทำได้เหมือนกัน
- **Delete Forever** — เฉพาะเมลใน Trash/Junk; Dialog ที่ Cancel เป็นปุ่ม default (Return = เก็บไว้) บอกหัวเรื่องเมื่อมีข้อความเดียว
  และจำนวนเมื่อหลายข้อความ
- **คีย์เดี่ยว** แบบ Gmail (e ! # i ⇧I ⇧U s v, ⌫/⌦ = Trash; `;` `:` เปิด/ยุบทั้ง conversation) และ chord แบบ Apple Mail
  ที่ใช้ได้แม้ปิดคีย์เดี่ยว (⌃⌘A, ⇧⌘J, ⌃⌘I, ⇧⌘U/⌥⌘U, ⇧⌘L, ⌥⌘→/⌥⌘←) อยู่ในตาราง `KEYS` ของ
  `triage`/`answer`/`conversation` (ดูหัวข้อ Settings และคีย์) — `shell/keys` อ่านตัวที่พิมพ์ด้วย `latin::shortcut_char`: layout ที่พิมพ์ตัวละติน
  ใช้ตัวที่พิมพ์ (E ของ Dvorak คือ E), layout อื่นเช่นไทยใช้ตัวของ US keyboard ที่ตำแหน่งนั้น (`tx.physical_key()`) — ตัดสิน
  ต่อ layout ด้วย `tx.key_base()` ไม่ใช่ต่อตัวอักษร: Shift-1 บนไทยพิมพ์ "+" แต่คือ "!"
- **คลิกไม่เอาโฟกัส** — `shell::view` เรียก `cx.keyboard_focus_only()`: ปุ่มที่คลิกไม่รับ keyboard focus (แบบ AppKit)
  คีย์เดี่ยวและ ⌘Z หลังคลิกจึงยังเป็นของหน้าต่าง และปุ่มที่หายไปพร้อมสิ่งที่มันทำ (Trash, Undo บน notice) ไม่ทิ้งโฟกัสให้ตกไป
  ที่ช่องค้นหา; text field และ list ยังรับโฟกัสเมื่อคลิก

## Sidebar และ preferences (`features/sidebar`, `app/prefs`)

- **`Arrangement`** — สิ่งที่ผู้ใช้จัด sidebar: ลำดับของ view ข้าม account (`View`: All Inboxes, Flagged, All Sent, All Mail
  — เก็บครบทุกตัวแม้ตัวที่ซ่อนอยู่ จึงอยู่รอดแม้ account มาและไป) และ account ที่ปิดไว้; feature ไม่รู้ว่าเก็บที่ไหน: ให้ host
  เป็นค่าธรรมดา (`order()` ชื่อคงที่เช่น `"all-inboxes"`, `closed()` เป็น `AccountId`) แล้วรับคืนด้วย `restore` ซึ่งไม่ล้ม:
  ชื่อที่ไม่รู้จักหรือซ้ำถูกข้าม view ที่ขาดต่อท้ายตามลำดับมาตรฐาน
  - ลาก view ด้วย rune-kit `Reorder` (`ReorderLanding::HalfRow` แบบ sidebar ของ desktop): `move_view` ย้ายในหมู่ที่แสดง
    ตัวที่ซ่อน (All Sent เมื่อมี account เดียว) คงที่ของมัน; กดโดยไม่ลากยังเป็นการเลือก
  - กดชื่อ account ปิด mailbox ของมันออกจากสายตาและเปิดคืน (`SidebarSection::on_toggle`, header บอก expanded)
  - badge: All Inboxes นับที่ยังไม่อ่าน, Flagged นับที่ flag ไว้ (สิ่งที่รอผู้ใช้; คำนวณครั้งเดียวต่อ `revision` ด้วย
    `rune::Selector`), All Sent / All Mail ไม่นับ; mailbox นับ unread เฉพาะที่เมลมาถึง (Inbox, Important, Custom)
  - จัดใหม่ทุกครั้ง → `SidebarHost::keep_arrangement` → app เก็บ
- **ลากเมลมาวางบน mailbox (`sidebar/taking`, `ore_core` `store/moving.rs`, `app/filing`)** — แถว mailbox ของ account รับ `Carried`
  ที่ลากออกจาก list (ดู ลากเมลมาวาง); view ข้าม account ไม่รับ และยังลากเรียงกันได้เหมือนเดิม
  - **กติกาอยู่ใน core ตาม role** — `MailStore::file_into(messages, to, open, conversations) -> Option<MailIntent>`: Inbox →
    `MoveToInbox`, Archive → `Archive`, Junk → `MarkJunk`, Trash → `Trash`, Custom → `move_to` ตัวเดียวกับ Move to… (มี label: label
    ของ mailbox ที่เปิดอยู่หลุดไปด้วย); ปลายทางที่รับได้ใช้กติกาเดียวกับ `move_targets` (account เดียวกับทุกฉบับ,
    `takes_moved_mail`, ไม่ใช่ที่ที่ทุกฉบับอยู่แล้ว) และ `None` เมื่อไม่มีอะไรเปลี่ยน (`would_change`)
  - **ไปไกลแค่ไหนใน conversation** — `MailStore::reach(action, messages, conversations)` กติกาเดียวกับคำสั่งของ reader: Trash พา
    reply ของผู้ใช้ไปด้วย, Archive และย้ายไปโฟลเดอร์พาที่อยู่ใน Inbox ออกด้วย
  - **แถวที่ไม่รับก็ไม่บอกว่ารับ** — `accepts_payload` ถาม `SidebarHost::takes` จึงไม่มี hover; แถวที่รับเปลี่ยนสีแบบแท็บของ Inbox
    ระหว่างที่เมลค้างอยู่ (`Arrangement::held_over` ล้างเมื่อปล่อย ลากออก หรือ Escape); ปล่อย → `SidebarHost::file` →
    `App::filing` → `App::perform_on_rows` (notice, Undo, สิ่งที่เลือก และคำขอถึง server เหมือน triage อื่น)
  - scene `filing` แสดงแถวที่มีเมลค้างอยู่
- **preferences (`app/prefs.rs`)** — `prefs.json` ใน config folder ของ Ore ผ่าน `rune::prefs::Prefs`:
  - อ่านครั้งเดียวตอนสร้าง `App` ก่อน frame แรก เพราะ frame แรกแสดงมัน (ไฟล์ไม่กี่บรรทัด) — ครั้งเดียวที่ UI thread อ่านไฟล์
  - `Preferences::keep(Preference)` ส่งให้ worker (`rune::task::serve("ore-prefs")`) เขียนตามลำดับที่เปลี่ยน; เขียนไม่ได้ →
    บอกครั้งเดียวต่อช่วงที่ล้ม (notice ปัญหา); `close` ตอน quit รอที่ยังไม่ได้เขียนไม่เกิน 2 s แบบเดียวกับเมล
  - ค่าที่อ่านไม่ได้ (ชนิดผิด หรือค่านอกตัวเลือก เช่น undo send ที่ไม่อยู่ใน `UNDO_SEND_CHOICES`) เป็นค่าเริ่มต้นของมัน;
    key คงที่: `sidebar.order`, `sidebar.closed-accounts`, `appearance`, `window.panes`, `reading.load-remote-content`,
    `sending.undo-send-seconds`, `shortcuts.single-keys`, `reading.text-scale-percent`, `inbox.tabs` — หนึ่ง key ต่อหนึ่ง `Choice`
    เพราะทุก `set` เขียนทั้งไฟล์
  - ขนาดตัวอักษรของเนื้อหาเมล (`Preference::TextScale`, `App::scale_text`) ไม่ใช่ `Choice` ของ Settings แต่มาจาก View
    menu และคีย์ ⌘+ ⌘- ⌘0; เก็บเป็น percent, ค่าที่อยู่ระหว่างขั้นหรือนอกช่วงลงที่ขั้นใกล้สุด (`TextScale::nearest`)
  - demo, snapshot และ test ใช้ `Prefs::memory()` จึงไม่แตะ preferences ของผู้ใช้; test ที่ต้องการไฟล์ใช้ `Prefs::at`
- **หน้าต่างจัดไว้อย่างไร (`app/layout.rs`)** — `Layout`: กรอบบน desktop (`Frame`), ความกว้างของ sidebar และว่าแสดงอยู่ไหม;
  key `window.frame`, `sidebar.width`, `sidebar.shown`; แท็บและ pane เก็บข้าง ๆ กัน (`window.tabs`, ดูหน้าต่าง: แท็บและ pane)
  - เก็บตอนปิด (`App::close` → `keep_layout`) ไม่ใช่ทุกครั้งที่เปลี่ยน เพราะการลากเปลี่ยนมันหลายครั้งต่อวินาที; กรอบล่าสุดมาจาก
    `on_placement` (`App::placed`) ซึ่งไม่ทำให้หน้าต่างวาดใหม่
  - `Frame` คือ `rune::WindowPlacement` ในรูปที่ serde เขียนได้ (pixel ของระบบ, จอและพื้นที่ที่ระบบให้หน้าต่าง); เปิดครั้งหน้า
    `Frame::placement` จัดกรอบให้อยู่ในพื้นที่นั้น: ใหญ่กว่า → เล็กลงพอดี (title bar และขอบคงอยู่), ล้นขอบ → เลื่อนเข้ามา;
    หน้าต่างที่ maximize หรือเต็มจอปล่อยให้ระบบจัด; ถูกเก็บไว้ใน Dock ก็เปิดแบบแสดง; จอที่ไม่อยู่แล้ว Rune ทิ้งตำแหน่งเอง
  - `lib.rs` สร้าง `App` ก่อนหน้าต่าง (`rune::App::init`) เพื่อให้ `window_placement` รู้กรอบก่อนหน้าต่างเปิด — ไม่มีการกระโดด
    หลังเปิด และ preferences ยังอ่านครั้งเดียว
  - ค่าที่อ่านไม่ได้ (ไม่ใช่ตัวเลข) เป็นค่าเริ่มต้น; ความกว้างของ sidebar ถูกจำกัดในช่วงที่ลากได้ (184–360)
    และดับเบิลคลิกขอบยังกลับไปที่ 240

## เขียนเมล (`ore_core::{compose, draft}`, `features/composer`, `app/compose`)

composer เขียน `Draft` และไม่เปลี่ยนเมลเอง: เก็บ ทิ้ง และส่ง ผ่าน `ComposerHost` ซึ่ง app ทำกับ store

- **เริ่มจากอะไร** — `Prefill` (ค่าล้วน): ข้อความใหม่, ลิงก์ `mailto:` หรือคำตอบจาก `compose::answer(store, original, text,
  Answer, zone)` ตามกติกาที่ mail client ใช้ร่วมกัน
  - "ตัวเอง" คือทุกแบบที่ mailbox เดียวกันถูกเขียน (`Account::owns`): `me+shop@` ของ Gmail, iCloud และ Microsoft และจุดใน
    address ของ gmail.com ไม่ทำให้เป็นคนอื่น — Reply All จึงไม่ cc กลับมาหาตัวเอง; ส่งจากได้ไหม (`can_send_from`) ยังเทียบตรงตัว
  - Reply ไปที่ Reply-To ไม่มีก็ผู้ส่ง; ตอบเมลของตัวเอง (`is_own`: From เป็น address ของ account หรือเป็น alias ที่ใช้ร่วมกันซึ่ง
    เมลอยู่ใน Sent, และ Reply-To ไม่ได้ชี้ไปหาคนอื่น) ไปหาคนที่เมลนั้นไปถึงแทน (To ที่ไม่ใช่ตัวเอง ไม่มีก็ Cc); Reply All cc ทุกคนที่เหลือ
    ไม่รวมตัวเองและไม่มีใครซ้ำ; ส่งจาก address ที่เมลส่งมาถึงเมื่อ account ส่งจากมันได้ (`Account::reply_sender`); quote ใต้
    "On …, … wrote:"; References ต่อ conversation (เมลขยะ: แค่ตัวมันเอง ไม่ต่อ conversation ที่ขยะอ้าง)
  - `text` ที่ quote คือ `ore_mime::text::quotable_text` (disk ทำใน `original`): text part หรือ HTML ที่ blockquote แต่ละชั้น
    เป็น `>` อีกตัว (`>> ` สองชั้น) — แบบเดียวกับที่ `compose::quote` ซ้อน quote เดิม (`> a` → `>> a`) คำตอบจึงเห็นว่าใครเขียน
    อะไรทุกชั้น ไม่ใช่ `body.plain` ที่ลบชั้นทิ้งไว้สำหรับค้น
  - Forward ส่งจาก address ของ account ยังไม่มีผู้รับ พร้อม block "Forwarded message" และไฟล์ของเมล
  - หัวเรื่อง "Re:" / "Fwd:" ไม่ซ้อน (`reply_subject`, `forward_subject`)
  - เมลต้นทางไม่อยู่ในกล่องพิมพ์: `Prefill::enclosure` = `Enclosure { kind: Forward | Quote, head, said, html, images }` แบบ
    Gmail — `head` คือบรรทัด "On …, … wrote:" หรือ block "Forwarded message", `said` คือ text ที่ quote ได้, `html` คือ HTML
    เดิมที่ปลอดภัยจะห่อ (`ore_mime::enclosing::enclosable`: หน้าจาก `document::enclosed` กับ style ของมันที่จำกัดอยู่ในหน้านั้น,
    `cid:` เป็น id ปกติ, รูปที่ Ore วางไว้แทนไฟล์แนบไม่ติดไปอีกครั้งเมื่อไฟล์นั้นไปกับ forward อยู่แล้ว; `None` = ไปเป็น text) และ
    `images` คือรูป inline ที่หน้านั้นอ้างจริง (disk เปลี่ยนชื่อเป็น id เดียวกับที่หน้าเรียก). composer แสดง Forward ใต้ข้อความทันที, Quote หลัง "…" (`composer-{n}-quoted`)
    พร้อม "Remove Quoted Text"; `Enclosure::text()` คือรูป text ของมัน (`> ` ทีละบรรทัดสำหรับ Quote). เมลที่เขียนเป็น HTML
    แสดงตามที่มันถูกเขียน: `Dock::enclosures()` คือที่ composer แสดงอยู่, app อ่านมันเป็น `Document` แบบ body ของ reader
    (`app/bodies/enclosed.rs`: สั้นอ่านบน frame, ยาวบน worker; รูปที่มันพกมา และรูปบนเว็บเมื่อผู้ใช้ตั้งให้โหลดเอง) แล้ว
    composer วาดด้วย `ore_page` (`composer-{n}-enclosed-body`, ลิงก์เป็นแค่คำ); ระหว่างอ่านแสดงแค่ head ไม่แสดง text แล้วเปลี่ยน
  - ส่ง: `OutgoingMessage::plain()` = ข้อความของผู้ใช้ + `Enclosure::text()`; HTML = ข้อความของผู้ใช้ (`html` หรือ
    `enclosing::lines`) ตามด้วย `div.gmail_quote` (head แล้ว HTML เดิม, ใน `blockquote.gmail_quote` เมื่อเป็น Quote) และรูปที่
    HTML อ้างจริงเป็น multipart/related — ผู้รับเห็นเมลต้นทางตามที่มันถูกเขียน ไม่ใช่แค่ text. style ของเมลที่ห่ออยู่ใน `<head>` ของ
    เมลที่ไป ไม่ใช่กลางเนื้อความ: Gmail อ่านแต่ที่นั่น และทีละ sheet ต่อ `<style>` ตามที่ผู้ส่งวาง (`Enclosed::sheets`) เพราะ Gmail ทิ้ง
    `<style>` ที่ใหญ่เกินราว 8 KB ทั้งอัน รวมเป็นอันเดียวแล้วหายหมด. ช่องว่างติดกัน เยื้องต้นบรรทัด
    และ tab ของผู้ใช้อยู่ครบใน HTML (`linkify::line_into`: `&nbsp;` แบบ Gmail) และ web address เป็นลิงก์ทั้งอันแม้บางส่วนมี
    รูปแบบ
- **รูปแบบข้อความ (`ore_core::formatting`, `composer/formatting.rs`, `composer/link.rs`, `ore_mime::formatted`)** — แบบ Gmail:
  แถบ Formatting Options ใต้ข้อความ (`composer-{n}-format-bar`, ปุ่ม Aa `composer-{n}-formatting` ซ่อน/แสดง) มี Bold, Italic,
  Underline, Strikethrough, สีตัวอักษร (เมนูสีของ Gmail), Numbered / Bulleted List, Indent Less / More, Quote, Remove
  Formatting และ Insert Link (dialog ที่เติม `https://` หรือ `mailto:` เอง). กล่องพิมพ์เป็น rich `TextEdit` ของ Rune ที่รับแค่
  mark และ block เหล่านี้ (ไม่มีขนาดตัวอักษร: Rune ไม่มี mark ของขนาด)
  - `Draft::formatting` = `Formatting { marks, lines }` — mark (`Bold` … `Link(href)`, `Color(hex)`) เป็นช่วง byte ของ `text`,
    line ทีละบรรทัด (`Paragraph` | `Bullet(level)` | `Numbered(level)` | `Quote`); `Formatting::replace` ขยับมันตามที่ text
    เปลี่ยน (signature ที่ตาม From ไป) จึงไม่ลอยไปทับคำอื่น. drafts และ Outbox เก็บมัน (column `formatting`, V21,
    `ore-store/src/formattings.rs`)
  - ส่ง: ข้อความที่มีรูปแบบไปเป็น HTML ของ `formatted::html` — `<div>` ต่อบรรทัด (บรรทัดว่าง `<div><br></div>`), `<ul>`/`<ol>`
    ซ้อนตามระดับ, `<blockquote>` แบบ Gmail, `<a>` `<font color>` `<b>` `<i>` `<u>` `<s>`, URL ที่ไม่ได้ทำเป็นลิงก์กลายเป็นลิงก์;
    plain text (`Formatting::plain`) เขียนรายการเป็น `* ` / `1. `, quote เป็น `> ` และลิงก์เป็นคำของมันตามด้วย ` <address>`
    (เว้นแต่คำนั้นบอก address อยู่แล้ว) — ข้อความไม่มีรูปแบบยังไปแบบเดิม
  - ⇧Return ในรายการขึ้นบรรทัดใหม่ในรายการเดิม (`Line::Continued`: ไม่มีจุดหรือเลขของตัวเอง, ไปเป็น `<br>` ใน `<li>` เดียวกัน และ
    เลขของรายการถัดไปต่อจากเดิม)
  - กล่องพิมพ์บอกแค่เมื่อ*คำ*เปลี่ยน: undo ตัวหนา หรือ Return ที่จบรายการบนข้อว่างไม่เปลี่ยนคำ `Writing` จึงถามรูปแบบเอง
    (`take_formatting`) เมื่อเวลาเดิน (`tick`) และก่อนส่งหรือออก (`settle`) — ที่ไปคือที่เห็น. คำที่ input method ยังประกอบอยู่
    (ญี่ปุ่น จีน เกาหลี) ก็เห็นอยู่ในกล่องแต่ field ยังไม่บอก `settle` จึงจบการประกอบ (`finish_composition`) ในทุก field ก่อน
    (`take_unfinished`) แล้วอ่านเฉพาะ field ที่เพิ่งจบหรือเพิ่งได้ชิป: draft ที่ไม่มีใครแตะไม่ถูกเก็บซ้ำ. คำและรูปแบบนั้นเป็นของผู้ใช้ ออกจาก draft
    ที่หายไปจาก Drafts แล้ว (`Saving::Left`) จึงยังเก็บมัน ส่วนชิปอย่างเดียวไม่
- **รูปในเนื้อความ (`Draft::pictures`, `Mark::Picture`, `composer/pictures.rs`, `app/bodies/drafted.rs`)** — แบบ Gmail:
  ปุ่ม Insert Photo (`composer-{n}-insert-photo`, dialog เลือกรูป) และไฟล์ที่ลากลงบนข้อความ (`Place::Text`) ที่เป็นรูปที่เมล
  แสดงได้ (png, jpeg, gif, webp) ถูกวางตรง caret, ไฟล์อื่นแนบตามปกติ; ลากลงที่อื่นของ composer = แนบ (`Place::Files`)
  - ⌘V (`pictures::pasted`, `on_input_paste` ของข้อความ): รูปอย่างเดียวบน clipboard (เช่น screenshot) วางตรง caret ชื่อ `image.png`
    แบบ Gmail, ไฟล์ที่ copy มาไปทาง `Place::Text`; รูปที่มากับคำ (เช่นตารางที่ copy มา) วางเป็นคำตามปกติ.
    คำที่ copy หรือ cut จาก composer หนึ่งไปวางในอีกอันพารูปของมันไปด้วย (`pictures::bring_along`: จาก composer ที่ยังเปิดอยู่ หรือ
    จาก Drafts: `MailStore::drafted_picture`); รูปที่ไม่มีใครถือแล้ววางเป็นคำของมัน ไม่ใช่รูปที่ผู้รับเปิดไม่ได้
  - รูปคือ `Mark::Picture(content_id)` ทับข้อความ `[image: ชื่อไฟล์]` (`picture_label`, แบบที่ Gmail เขียนรูปใน plain text) ซึ่ง
    ในกล่องพิมพ์เป็น pill ของ Rune (`picture:{id}`, caret ข้ามทั้งก้อน, ลบทั้งก้อน) วาดด้วย `pill_inline_image` ตามขนาดจริงไม่เกิน
    480 pt; ระหว่าง decode แสดงชื่อ. `Draft::new_picture_id` ไม่ซ้ำกับรูปของตัวเองหรือของเมลที่มันห่อ
  - app decode รูปบน image worker ของ Rune (`Bodies::refresh_drafted` จาก `Dock::pictures()`) แล้วปล่อยเมื่อไม่มี composer ถือ
  - ส่ง: `formatted::html` เขียน `<img src="cid:…">` แทนชื่อ (รูปที่อยู่ใต้ลิงก์กดได้), `builder` ใส่รูปที่ HTML อ้างจริงเป็น multipart/related (รูปที่ลบออก
    จากข้อความแล้วไม่ไป); drafts และ Outbox เก็บรูป (`draft_picture` / `outbox_picture`, V22, `ore-store/src/pictures.rs`: เขียน
    รูปใหม่ครั้งเดียวตาม Content-ID และลบที่ draft ไม่มีแล้ว)
- **ถามก่อนส่ง (`Draft::doubt`, `leaving::go`, `Asking::SendAnyway`)** — แบบ Gmail: ส่งได้แล้วแต่อาจไม่ใช่ที่ตั้งใจ → ถามก่อน
  (Send Anyway / Schedule Anyway หรือ Cancel กลับไปแก้): `Doubt::Empty` ไม่มี subject และไม่มีข้อความของผู้ใช้ (signature ไม่นับ,
  ข้อความที่ forward หรือ quote นับ), `Doubt::NoFiles` ข้อความของผู้ใช้พูดถึงไฟล์แนบ (attached / attachment / enclosed, "แนบ"
  ที่ไม่ใช่ แนบแน่น/แนบเนียน/แนบชิด; บรรทัด `>` ไม่นับ) แต่ไม่มีไฟล์. ถามหลังผ่านเรื่องผู้รับแล้ว ตอบแล้วไม่ถามซ้ำ (`Asked::Anyway`)
- **`Draft`** — field address เก็บ string ตามที่พิมพ์ address ที่ยังพิมพ์ไม่จบก็อยู่ครบ อ่านเป็น `Address` ตอนส่งเท่านั้น:
  `Draft::outgoing` → `OutgoingMessage` หรือ `Unsendable` (ไม่มีผู้รับ | entry ที่ไม่ใช่ address ทีละอัน | `NotFrom`: address ที่
  account ไม่ส่งจากแล้ว — ไม่ส่งในนามอื่นเงียบ ๆ ผู้ใช้เห็น From ใหม่ก่อน)
  - อักขระที่มองไม่เห็นซึ่งติดมากับ address ที่ copy จากที่อื่น (zero-width space, เครื่องหมายทิศทาง) ถูกตัดก่อนอ่าน (`clean_email`)
    เพราะไม่มี server ไหนรับ; ลิงก์ในข้อความก็จบที่อักขระพวกนี้ (`document/web.rs`)
  - entry ที่มี address มากกว่าหนึ่ง (`Jane <jane@x.com> bob@y.com`, `<a@x.com> <b@x.com>`, `<` ที่ไม่ปิด) อ่านไม่ออก
    ทั้ง entry ไม่เลือกอันหนึ่งแล้วทิ้งที่เหลือเงียบ ๆ; `<` `>` ใน quote หรือ comment เป็นส่วนของชื่อ (`address/list.rs`: `Brackets`)
  - `Draft::enclosure` อยู่แยกจาก `text`; drafts และ Outbox เก็บมัน (column `enclosure`, รูปใน `draft_image` /
    `outbox_image`, `ore-store/src/enclosures.rs`) และเมลที่ draft file ไว้คือ `Draft::plain()`
  - signature ของ account วางใต้ข้อความของผู้ใช้ เหนือ quote (`Signature { block, after }` จำว่าวางที่ไหน): เปลี่ยน From
    ข้าม account แล้ว signature ตามไป จนกว่าผู้ใช้จะแก้มัน; signature อย่างเดียวไม่นับเป็นเนื้อหา (`has_content`)
  - `Draft::take_up` — draft ที่เขียนที่อื่น (เมลใน Drafts ที่ไม่มี draft ของ Ore อยู่ข้าง ๆ) เป็น draft ของ Ore ที่ไม่มี signature
    ให้ย้าย. รูปในเนื้อความของมันมาเป็นไฟล์แนบ (`start::taken_up`) และ composer บอก: Ore เขียนต่อเป็นคำ รูปจึงไม่มีที่ยืน แต่ไม่หาย
- **Drafts ใน store (`store/drafts.rs`)** — `save_draft` file draft เป็นเมลใน Drafts ของ account (list, เปิด, ค้น และอยู่ใน
  conversation แบบเมลทั่วไป) แล้วเก็บ `Draft` ไว้ข้างเมลนั้น; save ครั้งถัดไป file ใหม่ใต้ `MessageId` เดิม (flag ยังอยู่); draft
  ที่ take up มา save ครั้งแรกแทนที่เมลต้นทาง — คนเขียนต่อเมลฉบับเดียว ไม่มีสำเนา; ไฟล์ที่ยังเป็น bytes เดิม (`Arc::ptr_eq`)
  ไม่เขียนซ้ำ; `discard_draft(id, taken_from, now)` ลบเมลที่ draft file ไว้ (หรือเมลต้นทางเมื่อยังไม่เคย save)
  - `save_draft(draft, taken_from, stamp)` — `Stamp` (เวลา + Message-ID) ของ save นั้นมาจาก app (`app::stamp`, unique สุ่ม)
  - draft ที่ไป (ทิ้ง, ส่ง — `queue` ใช้เวลาใน `Stamp`, หรือ draft ที่เขียนที่อื่นที่ take up มาแล้วย้ายไป account อื่น) ถูกลบจาก
    server ด้วยเมื่อ sync อยู่ (`doom` เหมือนลบถาวร) — ไม่กลับมาใน sync ถัดไป
  - **upload (`store/uploads.rs`)** — account ที่เก็บ draft บน server (Drafts มีชื่อบน server): ทุก save มี `Upload { stamp, stage }`
    รอ `HOLD` หลัง save ล่าสุด (`Again`) แล้ว `claim_saves(account, now)` แจก `DraftSave { copy: Draft::filed(account), stamp,
    mailbox, flags, replacing: สำเนาเดิม, tries }` ทีละ draft ครั้งเดียวจน `answer_save`: `Saved(ชื่อ)` → สำเนาใหม่เป็นของ draft
    (save ใหม่ระหว่างทาง → upload อีกครั้ง; draft ที่ไปแล้ว หรือย้ายไป account อื่นระหว่างทาง → สำเนาใหม่ถูก doom จาก account ที่
    upload นั้นไป และคำตอบของมันไม่แตะ upload ของ account ใหม่), `Later` → ลองใหม่ทีหลัง, `Refused`
    ของ save ล่าสุด → `Upload::Refused { why }`: draft อยู่ที่นี่ตามที่ save ไว้ ไม่มีใครแจกหรือเร่งมัน (`stage()` เป็น `None`)
    จน save ครั้งถัดไปซึ่ง upload ใหม่; `Refused` ของ save ที่มี save ใหม่กว่าตามมาแล้ว → save ใหม่นั้นไปต่อ (อาจถูกเก็บ).
    `Upload` = `Going { stamp, stage }` | `Refused { why }` — draft ที่ถูกปฏิเสธนับเป็น "กำลัง upload" (`is_uploading`) เพราะ
    save ล่าสุดของมันอยู่ที่นี่เท่านั้น: สำเนาเก่าบน server (ถ้ามี) จึงไม่ทับมัน. `refused_drafts()` = draft ที่ถูกปฏิเสธและยัง file
    ใน Drafts ของ account ใหม่สุดก่อน (`RefusedDraft { message, draft, why }`) — ย้ายออกจาก Drafts (เช่นลง Trash) คือปล่อยมันแล้ว
    draft ที่ take up จาก server แล้ว save ที่นี่แทนสำเนานั้นบน server
  - ออกจากหน้าต่าง Ore ไป app อื่น หรือปิด Ore: `end_hold` จบการรอ `HOLD` ของ upload ด้วย (`release_uploads`: ที่ล้มมาแล้วรอ
    รอบของมันตามเดิม) และการปิดรอ draft ที่กำลังไป (`has_unsent`) เท่ากับที่รอการเปลี่ยนอื่น — draft ที่เพิ่งเขียนจึงอยู่ที่โทรศัพท์
    เมื่อผู้ใช้ลุกจากเครื่อง ไม่ใช่เมื่อเปิด Ore ครั้งหน้า
  - ระหว่าง upload: flag ที่เปลี่ยนรอไปพร้อม upload (`releasable` ไม่ปล่อย), `requests_due` / `hurry` นับ upload ด้วย,
    `pending_work.drafts` นับ draft ที่ server ยังไม่มี save ล่าสุด (หรือ account ไม่เก็บบน server)
- **`Dock`** — composer ทั้งหมดของหน้าต่าง แต่ละอันมีที่ (`Seat`): `Corner` เกาะมุมล่างด้านท้าย หรือ `Inline` ใต้ conversation ที่มัน
  ตอบ. `Shown` = `Minimized` | `Corner(id)` | `FullSize(id)` | `Inline(id)` คืออันที่อยู่ข้างหน้า (กำลังเขียน: `front()`; key,
  คำถาม, ⌘J ไปที่มัน); `expanded()` คืออันที่ขยายที่มุมเท่านั้น. `bring_forward(id)` เอาอันไหนขึ้นหน้า (focus ใน field ของมันก็ทำ),
  `pop_out(id)` ย้ายคำตอบไปมุม (ปุ่ม Pop Out, หรือไป Subject ที่มีแต่ที่มุม; เมนูชนิดคำตอบของการ์ดปิดไปด้วย), `covers_foot()` = มี composer ที่มุม (ขยายหรือย่อ)
  ทับท้าย pane. ที่มุมขยายได้ทีละอัน ที่เหลือย่อเหลือ title bar เรียงเก่าไปใหม่; ที่มุมกว้างเท่าที่ layout ล่าสุดบอก (`room`, จาก `on_layout` ของแถว):
  อันที่ขยายคงความกว้างของมันเท่าที่ที่พอ ข้างมันอันที่ย่อบีบได้ถึง `MINIMIZED_MIN_WIDTH` ที่เหลือที่เก่าสุดหลบไปอยู่ในปุ่ม
  "N More" ที่ต้นแถว (`panel::fit`, `giving_way`) ซึ่งเปิดเมนูของพวกมัน เลือกแล้วอันนั้นขยาย — ไม่มีอันไหนตกขอบหน้าต่างจนกดไม่ถึง; `Opened` = `New` | `Answer(message, Answer)` | `Edit(message)` — ขอคำตอบ
  หรือ draft เดิมซ้ำคือดึง composer เดิมขึ้นมา; `Stage` = `Preparing` | `Writing`
  - **พิมพ์ได้ก่อนเมลต้นทางมาถึง (`preparing.rs`)** — คำตอบที่ยัง `Preparing` มีกล่องพิมพ์จริงซึ่งถือ keyboard อยู่
    (`Opened::ahead_field`: To ของ Forward, ข้อความของ Reply) สิ่งที่พิมพ์
    ระหว่างรอไปอยู่ต้นข้อความเมื่อมันเริ่ม พร้อม caret ที่เดิม รวมคำที่ input method ยังประกอบไม่จบ; ปิดหรือทิ้งขณะที่พิมพ์ไว้แล้วถาม
    แบบข้อความที่ยังไม่มีที่เก็บ. draft จากที่อื่นไม่มีกล่องพิมพ์ เพราะคำของมันยังไม่มาให้พิมพ์ต่อ แต่ที่ของมันถือ keyboard ไว้ (`held`,
    `composer-{n}-opening`): คีย์ที่ไม่มี ⌘/⌃ ถูกกลืน ไม่งั้นตัวอักษรที่พิมพ์กลายเป็นคีย์ลัดของเมลที่อยู่ข้างหลัง (⌫ ลบมันได้).
    เมื่อเริ่มแล้ว field ได้ keyboard เฉพาะเมื่อผู้ใช้รออยู่ที่นั่น (`is_typed_ahead_in`) ไม่ดึงไปจากช่องค้นที่เขาพิมพ์อยู่
  - **คำตอบแบบ Gmail (`inline.rs`)** — Reply / Reply All / Forward ขณะ reader แสดง conversation ของข้อความนั้น
    (`ComposerHost::answers_here`: app ดูว่า page pane แสดงอยู่และ conversation ที่เปิดมีข้อความนั้น — กติกาเดียวที่ `inline::shown_at`
    ใช้ตัดสินทั้งการ์ดที่วาด, draft ที่ reader ไม่วาดซ้ำ และ composer ที่ต้องพามามุม) เปิดเป็นการ์ดใต้ข้อความสุดท้าย
    (`surface::card`, ขึ้นมาหนึ่งก้าว): face ของ From, ไอคอนชนิดคำตอบ, ชื่อผู้รับบรรทัดเดียว (กดแล้วแสดง To/Cc/Bcc แทน:
    `Writing::shows_recipients`), Pop Out; ข้อความเริ่ม 4 บรรทัดแล้วโตตามที่เขียน, ท้ายการ์ดเหมือน composer ที่มุม (`sheet`).
    หน้าเลื่อนไปหาการ์ดทุกครั้งที่มันขึ้น (`inline::reveal`, `Tx::scroll_center`) เป็นการเลื่อนครั้งเดียวตั้งแต่กด Reply จนการ์ดนิ่ง แม้
    ต้นทางมาถึงกลางทาง: `Writing::comes_up` บอกว่าการ์ดกำลังขึ้น ช่องที่ได้ keyboard จึงไม่กระโดดไปหา caret เองจนตัดการเลื่อน และ
    `composer::comes_up` ให้ `App::poll` ขอ `Tx::animated` (Rune ให้สิ่งที่ thread อื่นนำมาขึ้นทันที แต่นี่ยังเป็นผลของการกดนั้น). เล็งทั้งการ์ด ยกเว้นเมื่อมันแสดงเมลที่ห่ออยู่
    (Forward) ซึ่งเล็งแค่ส่วนที่เขียน เพราะของที่สูงกว่า pane เลื่อนไปหยุดที่ท้ายของมัน และ To จะหายไปเหนือขอบ; เลื่อนอีกครั้งเมื่อข้อความ
    ข้างบนอ่านเสร็จ (`ComposerHost::awaits_text_of`) เพราะมันเพิ่งยาวขึ้นและดันการ์ดลงไป (Reply จาก notification). ที่อื่น (calendar,
    page pane ปิด) คำตอบเปิดที่มุมเหมือนเดิม
  - **เปลี่ยนชนิดคำตอบ (`answering.rs`)** — ไอคอนชนิดคำตอบ + ▾ บนการ์ดเปิดเมนูแบบ Gmail (`Asking::Answering`): Reply / Reply All /
    Forward (radio; ชนิดที่ composer อื่นตอบข้อความนั้นอยู่แล้วกดไม่ได้), Edit Subject (pop out แล้ว keyboard ที่ Subject), Pop Out.
    `answering::switch` คิดคำตอบใหม่จาก `compose::answer` ด้วยสิ่งที่ enclosure เก็บไว้ (`said`, `html`, รูป) แล้ว
    `Draft::answer_as` เปลี่ยนผู้รับ หัวเรื่อง in-reply-to/references และ enclosure — สิ่งที่คนเขียน Bcc และ From คงอยู่ และคนที่ผู้ใช้
    เพิ่มเองใน To/Cc ก็อยู่ (`Heading` จำว่าคำตอบเริ่มจากใคร จึงแยกได้ว่าใครถูกเพิ่ม); Forward ที่กลับเป็น reply ไปหาแค่คนใน
    conversation กับคนที่เพิ่มไว้ตอนเป็น reply (`Added`) ไม่ใช่คนที่ตั้งใจจะ forward ให้ รวมทั้งใน Bcc; reply ที่ถูกเอา quote ออกยังไม่มี quote. `Carrying` (`Nothing` | `Asked` | `Carried(files)`) ของแต่ละ composer: เปลี่ยนเป็น Forward ขอ
    `read_message(files: true)` (`Asked`; `Dock::is_preparing`/`is_settled` รอมัน) → `start::read` ส่งให้ `answering::carry` ซึ่งแนบไฟล์
    และใส่ข้อความเต็มของเมล เก็บทันที (`autosave::Event::Changed`); เปลี่ยนกลับเป็น reply เอาเฉพาะไฟล์ที่ forward พามาออก. ไฟล์ที่
    พามาไม่นับว่าคนเขียน (`Composer::holds_theirs`, `Draft::says_anything` ไม่นับไฟล์) forward ที่ไม่ได้เขียนอะไรจึงหายไปเมื่อออกจาก
    conversation
    ส่วนที่เขียนของการ์ดมี key ตามชนิดคำตอบ (`composer-{n}-written-answer-{way}`) ในกรอบ `motion::stepping`: เปลี่ยนชนิดแล้วของเดิมไป
    ทันทีและของใหม่จางเข้าที่เดิม แทนการไหลผ่านกันระหว่าง field และ forward ที่เพิ่งแสดง
  - `composer::follow_reader(host)` จาก `App::poll`: คำตอบที่ reader ไม่แสดง conversation ของมันแล้ว — ข้อความที่ตอบหายไป
    → ไปมุม (ที่เขียนไว้ยังอยู่); ไม่มีอะไรเป็นของคนเขียน (ข้อความนอกจาก signature, รูป, ไฟล์ที่เขาแนบเอง, ผู้รับหรือหัวเรื่องที่เขาแก้)
    → ทิ้ง; มี (`Composer::holds_theirs`, รวมคำสั่งที่พิมพ์ไว้ให้ผู้ช่วย AI และข้อความที่มันกำลังเขียน) → ออกจากข้างหน้า รอ conversation ของมันกลับมา. ขอคำตอบเดิมจากที่ที่ไม่เห็น conversation ของมันพามันไปมุม
  - `composer::open(host, Request)`: ข้อความใหม่และ draft ที่เขียนที่นี่เริ่มทันที; คำตอบและ draft จากที่อื่นขอ
    `read_message` → app อ่าน body (+ ไฟล์เมื่อ forward หรือ take up) บน disk thread หลัง save → `composer::read`; ได้ไม่ครบที่ขอ
    (quote ได้แค่ preview, ไฟล์ที่หาไม่เจอ) composer บอก
  - **`Originals` (`app/compose/originals.rs`)** — state machine ต่อ composer ที่ยัง `Preparing`: `Disk` → body ไม่อยู่ที่นี่ →
    `Server { read }` (ขอ server ทั้งฉบับ `Wanted::Now`, เก็บสิ่งที่ disk อ่านได้ไว้) → มาแล้ว → `Downloaded` (อ่าน disk อีกครั้ง
    หลัง save: body และไฟล์ที่เพิ่ง list เช่นของ Graph) → เริ่ม; server ให้ไม่ได้หรือไม่มี server (เมลที่อยู่ที่นี่อย่างเดียว,
    account รอ sign in) → เริ่มจาก `read` ทันที (preview + บอกว่าไม่ครบ). เมลที่มาถึงขณะ disk ยังอ่านอยู่ (reader ขอไว้ก่อน)
    → `Overtaken`: อ่านซ้ำแทนการขอ server รอบสอง; composer ที่ปิดระหว่างรอ (รวมของ account ที่ลบ) ถูกลืม
    (`Dock::is_preparing`)
  - `Asking` ทีละอย่างทับหน้าต่างขณะ composer ขยาย: เมนู From, ถามก่อนทิ้ง draft ที่มีเนื้อหา, ถามก่อนปิดข้อความที่ไม่มีที่เก็บ
    (ขยาย composer ที่ย่ออยู่ให้เห็นคำถาม), สิ่งที่ต้องบอก (เช่นส่งไม่ได้เพราะไม่มีผู้รับ แล้วพาไปที่ field นั้น); ระหว่างถาม
    คีย์ของหน้าต่างไม่ทำงาน (`Dock::is_asking`)
  - **From ที่หายไป (`following.rs`)** — ที่เขียนไว้ไม่หาย: ข้อความย้ายไปที่ที่เหลือแล้วบอก (ข้อความเดียวกับ Ore เดิม)
    - `composer::account_removed(host, id)` (ก่อน store ลบ account): composer ที่เขียนจากมันไป account แรกที่เหลือและมี Drafts
      (`Writing::moved_to` → `Event::Changed` เก็บทันที — `save_draft` ของ store ย้าย draft ฉบับเดิมไป Drafts ของ account นั้น)
      แล้วบอก "Account Removed"; ไม่มี → ข้อความไม่มีที่เก็บ: autosave ข้าม (`is_kept_somewhere`), ปิดแล้วถาม (`Asking::Close`);
      composer ที่ยัง `Preparing` คำตอบหรือ draft ของเมลของมันปิด เพราะสิ่งที่จะเริ่มจากไปกับ account — เว้นแต่ผู้ใช้พิมพ์ไว้แล้ว
      ซึ่งไปต่อเป็นข้อความใหม่ (`start::go_on_without`); Forward ที่ยังรอไฟล์ของเมล
      ของมัน (แม้ส่งจาก account อื่น) เลิกรอ ส่งได้โดยไม่มีไฟล์เหล่านั้น และบอกในข้อความเดียวกัน
    - `composer::follow_accounts(host)` หลัง `edit_account` และ sync poll ที่เปลี่ยน store: address ที่ account ไม่ส่งจากแล้ว
      (alias ที่เอาออก หรือรายชื่อ send-as ใหม่ของ Gmail) → address ของ account เอง + "From Address Unavailable"; ข้อความที่ไม่มีที่เก็บ
      → account แรกที่มี Drafts (account ที่เพิ่งเพิ่มมีเมื่อ server list mailbox แล้ว) และคำถามก่อนปิดหายไป; เรียกซ้ำโดยไม่มีอะไร
      หายไม่เปลี่ยนอะไร
  - **draft ที่ไปจาก Drafts โดยไม่ใช่ composer ของมัน (`following::follow_drafts`)** — ส่ง ลบ หรือเขียนทับจากเครื่องอื่นขณะ composer
    เปิดอยู่: ถ้าเก็บต่อเงียบ ๆ draft ที่จบไปแล้วจะกลับมา และกด Send คือส่งซ้ำ. `Writing::filed` คือเมลที่ draft file ไว้ (ที่ save ล่าสุดคืนมา
    หรือ draft ที่เขียนที่อื่นที่ take up มา); เมลนั้นไม่ใช่ draft แล้ว (`MailStore::is_draft`: อยู่ใน Drafts และไม่อยู่ใน Trash — Gmail ยังติด
    label DRAFT ให้ draft ใน Trash; จึงนับที่ทิ้งจาก list ของ Ore เองด้วย) → `Saving::Left { changed }` ซึ่งนาฬิกาไม่เก็บ
    และ composer ถาม `Asking::Left` เมื่อไม่ได้ถามอย่างอื่นอยู่และยังมีอะไรให้เขียนต่อ; เมลนั้นกลับเป็น draft เอง (undo การทิ้ง) → `Event::Back`:
    คำถามหายไป ส่วนที่แก้ระหว่างนั้นถูกเก็บ. Keep Writing → เก็บทันทีเป็น draft อีกครั้ง (`go_on_anyway`; ที่อยู่ใน Trash ออกมา), Close Message →
    ปิดโดยไม่แตะ store (`let_go`). ส่งหรือตั้งเวลาขณะนั้นถามก่อนเสมอ (`leaving::ready`); ปิดหรือออกจาก Ore ก่อนตอบเก็บเฉพาะที่แก้หลังจากมันไป
    (`changed`: ส่วนนั้นอยู่ที่นี่ที่เดียว) และไม่ลบสำเนาใน Trash ถาวร. เรียกต้น `composer::poll` ทุกครั้ง (ก่อนเก็บอะไร) และหลัง sync ที่เปลี่ยน store. ถูกแก้หรือลบไม่แยกบอก:
    server บอกแค่ว่าสำเนาหายไป
  - คีย์ของ composer มาก่อน field (`keys.rs`): ⇧⌘D ส่ง, ⇧⌘A แนบไฟล์, ⇧⌘⌫ ทิ้ง, ⌥⌘1–4 ไป To/Cc/Bcc/Subject; ⌘N ของหน้าต่าง
    ทำงานจากใน composer ด้วย. คีย์รูปแบบของ Gmail ทำงานเมื่ออยู่ในข้อความ: ⌘B/⌘I/⌘U, ⇧⌘X ขีดฆ่า, ⇧⌘7 / ⇧⌘8 รายการเลข /
    จุด, ⇧⌘9 quote, ⌘[ / ⌘] indent, ⌘\\ ล้างรูปแบบ, ⌘K ลิงก์
  - field ที่ได้ keyboard (⌥⌘1–4, alert, Tab) เลื่อนกลับมาให้เห็นแม้ข้อความยาวเลื่อนมันออกไป; คำที่ยาวกว่าบรรทัดใน body
    (เช่นลิงก์) ตัดขึ้นบรรทัดใหม่ (`wrap_anywhere`) ไม่ล้นขอบ composer
  - วางข้อความหลายบรรทัดลง field บรรทัดเดียว (`on_input_paste` ของ To/Cc/Bcc/Subject): field ของ Rune ตัด line break ทิ้ง
    คำสองฝั่งจึงติดกัน ("HelloBcc:", "a@x.comb@y.com") — Subject ต่อบรรทัดด้วยช่องว่าง (`ore_core::joined_lines`), field address
    ให้บรรทัดละ entry คั่นด้วย comma (`pasted_entries`, เช่นคอลัมน์ที่ copy จาก spreadsheet); ไม่มี line break ปล่อยให้ field วางเอง
  - ข้อความที่ลากจากแอปอื่นมาวางบน field: editor ของ Rune รับ text drop เองแล้ว (ตัดขึ้นบรรทัดทิ้งใน field บรรทัดเดียว คำสองฝั่ง
    จึงติดกัน) field ของ header จึงมี drop zone ของตัวเองทับทั้ง field (`fields::drop_zone`: `on_drop_text` อย่างเดียว pointer
    และ keyboard ยังถึง editor ข้างใต้ — zone ที่วาดทีหลังชนะ) ส่วน body รับตรงขอบรอบ editor:
    อ่านตำแหน่งในข้อความใต้จุดที่ปล่อย (`Tx::drop_point` → `Tx::text_offset_at` บน editor ของ rune-kit,
    `<field>/value/input` หรือ `<body>/input`) แล้วใส่ตรงนั้น — Subject บรรทัดเดียว (`joined_lines`), body ตามที่เป็น;
    field address ต่อท้าย entry ที่มีอยู่ (`pasted_entries` แบบเดียวกับที่วาง) เพราะวางกลาง entry อื่นจะทำให้ทั้งคู่เสีย; field นั้นได้ keyboard,
    undo ได้ทีละครั้ง; ลากไฟล์ (พร้อมข้อความ) ยังไปที่การแนบไฟล์ของ composer
  - ผู้รับเป็นชิปแบบ Gmail (`recipients.rs`): แต่ละคนใน To/Cc/Bcc เป็น `Mark::Pill` ของ Rune ที่ id คือ entry ตามที่ส่ง
    (`Ploy Srisuk <ploy@example.com>`) และแสดงชื่อ (ไม่มีชื่อก็ address) — caret ข้ามทั้งชิป, Backspace ลบทั้งคน, copy ได้
    address (`pill_copy_text`). draft ยังเก็บ field เป็นข้อความ (`recipients::field`: id ของชิปกับคำที่พิมพ์ คั่นด้วย comma).
    entry กลายเป็นชิปเมื่อจบแล้ว (`ore_core::finished_entries`: หลัง `,` `;` `>` หรือ address ครบแล้วตามด้วยช่องว่าง — ที่ยัง
    พิมพ์อยู่อย่าง `ploy@x.co` ไม่นับ), เมื่อเลือกจากคำแนะนำ, เมื่อวาง/ลากมา, และทุก entry ที่เป็น address เมื่อออกจาก field;
    ที่ไม่ใช่ address คงเป็นคำให้ผู้ใช้แก้. ชิปเกิดตรงที่ entry ยืนอยู่ (`ore_core::typed_entries` บอกช่วงของแต่ละ entry,
    `replace_with_pill` ใน `undo_group` เดียว) ลำดับจึงเป็นตามที่พิมพ์ caret ไม่กระโดด เป็น undo หนึ่งครั้งและประวัติก่อนหน้ายังอยู่
- **autosave (`autosave.rs`)** — state machine `Saving`: เก็บ `PAUSE` (0.5 s) หลังหยุดพิมพ์ และทุก `LONGEST` (5 s) ระหว่างพิมพ์ต่อ
  งานเขียนยาว ๆ จึงไม่เสี่ยงทั้งก้อน; ปิด composer เก็บที่ยังไม่เก็บทันที และ draft ที่ไม่เหลืออะไรถูกทิ้ง ไม่ค้างใน Drafts
  (`leaving::leave` ตัวเดียวทั้งตอนปิด composer และตอน Ore ปิด).
  account ที่ยังไม่มี Drafts (เพิ่งเพิ่ม, server ยังไม่ list) → `Unkept`: ถือว่ายังไม่เก็บ, `follow_accounts` เก็บทันทีที่มี Drafts
  และการแก้ครั้งถัดไปลองเก็บใหม่ (`Edited`) — เปลี่ยน From ไป account ที่มี Drafts จึงกลับมาเก็บเอง. draft ที่ไปจาก Drafts
  โดยไม่ใช่ composer ของมัน → `Left`: ไม่เก็บกลับเองจนผู้ใช้บอกว่าเขียนต่อ (`GoOn`) หรือมันกลับมาอยู่ใน Drafts เอง (`Back`)
- **ส่งและปิดรอไฟล์ของ Forward (`Dock::can_send`, `Composer::awaits_files`)** — composer ที่เปลี่ยนเป็น Forward ขณะไฟล์ของต้นทาง
  ยังมาไม่ถึง ส่งไม่ได้จนมาครบ (ปุ่ม, คีย์, ตั้งเวลา ถามที่เดียวกัน); ปิดก็รอ: `Asking::CloseWithoutFiles` แล้วปิดเองเมื่อมาครบ
- **ออกจาก Ore (`quitting.rs`)** — `leaving::loses` ตอบที่เดียวว่าปิด composer แล้วอะไรหาย (ข้อความที่ไม่มีที่เก็บ, ไฟล์ที่ยังมาไม่ถึง)
  ทั้งตอนกดปิดและตอนออก. ⌘Q, ปิดหน้าต่าง, logout และ Restart to Update ถาม `App::may_quit` ก่อน: มีอะไรจะหาย → composer
  นั้นขึ้นหน้าแล้วถามคำถามเดียวกับตอนปิด, Settings ปิดไม่ให้บัง, `QuitResponse::Defer`; `App::poll` → `composer::quit_answered`:
  `GoOn` → `Tx::request_quit` (ถาม composer ถัดไปต่อ), `Stay` → `Tx::cancel_quit`. composer อื่นหรือสิ่งที่ต้องบอก (`Composer::is_telling`) ขึ้นมาแทนคำถาม = `Stay`
  ไม่ให้ Ore ปิดตัวเองทีหลัง และไม่ทิ้งการปิดให้ค้างไร้คำตอบ. ปิดเครื่องบน Windows ไม่รอคำตอบ
- **กลับมาเขียนต่อ (`composer::go_on(host, draft)`)** — Undo Send, Edit จาก Outbox และการส่งที่ถูกปฏิเสธ เปิด `Draft` ที่ถือไว้
  โดยตรง ไม่ผ่านเมลใน Drafts จึงไม่หายแม้ account ไม่มี Drafts
- **ไฟล์ที่แนบ** — จาก file dialog ของระบบ (⇧⌘A, ปุ่ม) หรือลากมาวาง → `ComposerHost::read_files` → app อ่านทีละไฟล์บน worker
  ของ batch นั้น (`Attaching`) แล้ว `composer::attach(batch, index, read)` ทันทีที่แต่ละไฟล์อ่านเสร็จ; ระหว่างนั้น chip แสดงชื่อ
  และ × (`coming-{attempt}-{index}-stop`) ให้หยุดไฟล์ที่ช้า (`Writing::stop`: ไม่รอแล้ว มาทีหลังก็ทิ้ง) และส่งรอจนไฟล์ที่ยังรออยู่
  มาครบ (`Coming { files, unattached }`); ที่แนบไม่ได้ (`Unattached`) เก็บไว้บอกรวมในประโยคเดียวเมื่อไฟล์สุดท้ายของ batch มาหรือ
  ถูกหยุด: อ่านไม่ได้ (รวม folder, pipe, device — ดู metadata ก่อนเปิด เพราะ pipe
  ไม่มีวันจบและจะค้างทั้ง batch) | ใหญ่เกิน `OutgoingAttachment::LARGEST` (150 MB, อ่านไม่เกินนั้นแม้ไฟล์โตระหว่างอ่าน)
- **`mailto:`** — `ore_mime::mailto::parse` อ่านแค่ to/cc/bcc/subject/body (ไม่รับ attach: ลิงก์ส่งไฟล์ออกจากเครื่องไม่ได้;
  control character ใน field ผู้รับทิ้งทั้ง field จึงเริ่ม header เองไม่ได้) → `App::write_to`:
  - ลิงก์ในเมล: `open_link` ส่ง `Destination::Mail` มาที่นี่แทนการเปิดด้วย app อื่น
  - ระบบเปิดลิงก์ด้วย Ore: `AppSpec::on_open_url` → `App::open_url` (บน macOS ลิงก์ที่ launch Ore มาก่อน frame แรก)
  - `MailEvent::Write(prefill)`: เมลยังโหลดไม่เสร็จ (`Mail::Opening(waiting)`) ลิงก์รอในนั้นตามลำดับ แล้ว `Loaded` → `MailEffect::Write`
    → `App::write_links` เปิดทีละอัน; เปิดเมลไม่ได้ (`Failed`/`Unopened` ทั้งที่รออยู่และที่มาทีหลัง) → `MailEffect::Unwritten`
    → notice "Ore can’t open its mail right now…" แทนการทิ้งเงียบ ๆ; ไม่มี account ให้ส่งจาก → "Add an account first…"
  - ทั้งสองทางปิด Settings ก่อน (`App::close_settings`, ตัวเดียวกับที่ notification และ alert ใช้): Settings คลุมทั้งหน้าต่าง
    composer หรือ notice จะจมอยู่ข้างหลัง
  - เขียนจาก account ของ mailbox ที่หน้าต่างแสดง (`Scope::Mailbox`) ไม่งั้น account แรก — New Message (⌘N, ปุ่ม) ก็เหมือนกัน

## ส่งเมล (`ore_core::outbox`, `store/outbox.rs`, `app/outbox`, `features/outbox`)

เมลที่ส่งออกจาก Drafts ไปรอใน outbox ของ store แต่ละฉบับมี `Phase` และเปลี่ยนได้ทาง `outbox::step(&mut Phase, Event) -> Effect`
ทางเดียว; store เก็บสิ่งที่ step ทิ้งไว้ app ทำ effect

- **`Phase`** — `Held { until }` (รอให้ undo) → `Sending { tries, maybe_sent }` → ไปแล้ว (ออกจาก outbox, file สำเนาใน Sent ต่อ
  conversation) | `Retrying { at, tries, error, maybe_sent }` | `Unsent { tries, error, maybe_sent }`. `maybe_sent` ติดแล้วติดเลย:
  ฉบับที่อาจถึงไปแล้ว ส่งอีกครั้งแล้วต่อไม่ติดหรือถูกปฏิเสธ ก็ยังอาจถึงไปแล้วจากครั้งก่อน
- **`SentCopy { id, draft, stamp, filed_as, stage }`** — ไปแล้วจาก account ที่ server ไม่เก็บสำเนา (`!keeps_sent()`) และ Sent ของมันมีชื่อบน
  server: สำเนาต้อง file ใน Sent ของ server ด้วย. `stage` คือ `request::Stage` (`Due { at, tries }` → `Asked { since, tries }`)
  ผ่าน `request::step` เหมือน request: `Tick` → ขอ, `Later` → รอ `wait_after(tries)`; ไม่แสดงใน Outbox (เมลไปแล้วสำหรับผู้ใช้)
  - `Failure` บอกว่าลองใหม่ได้ไหม: `Later` (ไม่มีเน็ต, server ยุ่งหรือล่ม) → `Retrying` 15 s แล้วเท่าตัวทุกครั้ง ไม่เกินชั่วโมง;
    หรือทันทีที่ sync ของ account กลับมาอ่าน server ได้จนจบ (`Hurry`, ดู `Reach` ใน Sync);
    `Refused` (ผู้รับที่ server ไม่รับ, เมลใหญ่เกิน) → `Unsent`; `Uncertain` (คำตอบของ server ไม่มา อาจถึงแล้ว) →
    `Unsent { maybe_sent: true }` — สองอย่างหลังไม่ลองเองจนกว่าผู้ใช้สั่ง
  - event: `Tick(now)` · `Sent` · `Failed(failure, now)` · `TakeBack` (เฉพาะ Held) · `SendNow` (Retrying/Unsent) · `Withdraw`
    (Retrying/Unsent: เอาไปแก้หรือทิ้ง) · `Hurry(now)` (เฉพาะ Retrying: ถึงเวลาเลย, `tries` คงเดิม) · `Closing` (เฉพาะ Held: Ore กำลังปิด ไม่มีใคร undo ได้แล้ว จึงไปเลย ไม่รอเปิดครั้งหน้า);
    event ที่ไม่มีความหมายใน phase นั้นเป็น `Effect::None`
  - `Phase::reopened` — เปิด Ore ใหม่ ฉบับที่กำลังส่งตอนปิดอาจถึง server แล้ว จึงเป็น `Unsent { maybe_sent: true }` รอผู้ใช้
    ไม่ส่งซ้ำเอง
- **store** — `queue(draft, stamp, hold_until)` ตรวจว่าส่งได้ (`Draft::outgoing`) แล้วเอาออกจาก Drafts; `send_due(now)` เริ่มทุกฉบับ
  ที่ถึงเวลา เก่าก่อน; `send_held()` (ตอนปิด) เริ่มทุกฉบับที่ยัง Held; `delivered` / `not_delivered` / `take_back` / `send_now` / `withdraw` เป็น step ละหนึ่ง event;
  `outbox_due()` บอกเวลาที่ต้องปลุกครั้งถัดไป (รวมสำเนาที่ต้อง file); `Stamp { date, unique }` ทำ Date และ Message-ID ครั้งเดียว
  ตอนส่ง ทุก try จึงเป็น bytes เดิม และสำเนาที่ file คือเมลที่ไปจริง
  - `delivered` ทำเครื่องหมาย Answered ให้เมลที่ฉบับนี้ตอบ (`mark_answered`: ตอนไปถึง server ไม่ใช่ตอนกด Send, forward ไม่นับ)
    ไปถึง server ของเมลนั้นแบบ flag อื่น เมื่อ server เก็บได้ (IMAP `\Answered`)
  - ตัวแทน (stand-in, `store/standing_in.rs`): `delivered(id, &Receipt, at)` file สำเนาใน Sent ทันทีให้เห็น (ข้อความเต็มตามที่ไป
    รวม quote: `Draft::plain`) จนสำเนาของ server มาแทน —
    เมลหนึ่งฉบับอยู่ที่นี่ครั้งเดียวเสมอ. `Receipt { message_id, kept_as }` คือสิ่งที่ server ตอบตอนรับเมล: `kept_as` ชื่อที่ server
    เก็บสำเนาไว้ ตัวแทนถือเป็น `ServerCopy` ตั้งแต่แรก (อยู่บน disk ด้วย) สำเนาที่ sync มาชื่อเดียวกันจึงเข้าแทน. **Message-ID ใช้แทน
    ชื่อไม่ได้เมื่อ server บอกชื่อ**: Gmail API ส่งเมลด้วย Message-ID ของตัวเอง (`CA…@mail.gmail.com`) แทนของ Ore. ไม่บอกชื่อ (SMTP,
    Outlook, demo) → รู้จักกันด้วย Message-ID
    - sync เอาสำเนามาก่อนคำตอบของการส่งถูกรับเข้า (`kept_copy`: ชื่อ หรือ Message-ID ของฉบับใน Sent) → ไม่ file ตัวแทน
    - ตัวแทนไม่มีชื่อที่ค้างจากการเปิดครั้งก่อน ของ account ที่ server เก็บสำเนาเอง (`stand_ins_left`, หาตอน `restore`) ออกเมื่อ scope ของมัน
      ถูกอ่านถึงปัจจุบัน (`relieve_stand_ins`: มี cursor และ `On { more: false }`) เพราะสำเนาของ server อยู่ที่นี่แล้ว — เก็บกวาดฉบับซ้ำที่ Ore
      รุ่นก่อนทิ้งไว้ และกรณี server เปลี่ยน Message-ID โดยไม่บอกชื่อ; account ที่ server ไม่เก็บสำเนาไม่เกี่ยว (ฉบับที่นี่อาจเป็นฉบับเดียว)
  - สำเนา: `delivered` เก็บ `SentCopy` (ถึงเวลาทันที); `file_due(now)` เริ่มทุกสำเนาที่ถึงเวลา; `copy_filed` จบ; `copy_not_filed(id,
    error, now)` — `stops_all` (ไม่มีเน็ต, server ยุ่ง, sign in) → รอแล้วลองใหม่, อื่น ๆ → ทิ้งแล้วคืนสำเนาให้บอกผู้ใช้ (ฉบับที่ file
    ไว้ที่นี่อยู่ที่นี่อย่างเดียว); เปิด Ore ใหม่ สำเนาที่กำลัง file ตอนปิดลองใหม่ทันที (`Stage::reopened`: หา Message-ID ก่อนอยู่แล้ว);
    ลบ account เอาสำเนาไปด้วย และ `pending_work.changes` นับมัน; ผู้ใช้ลบฉบับใน Sent ที่นี่ถาวรก่อน (`SentCopy::filed_as`) →
    ไม่ file แล้ว (`leave_unfiled`) ไม่งั้นมันกลับมาจาก server
- **app** — `App::send` (จาก composer หลัง save draft ล่าสุด): `queue` ด้วย hold `choices.undo_send` (เลือกใน Settings: ปิด, 5–30 s) → notice
  "Sending…" + Undo และ ⌘Z (`Change::Send` ใน `History`) → `unsend` เอาคืนแล้วเปิด composer อีกครั้ง (`composer::go_on`)
  - ทุก poll สองจังหวะ: `take_handed` ก่อน sync, `start_due` หลัง `poll_sync` (sync อาจเพิ่งถึง server และเร่งเมลที่รออยู่: ออกใน poll
    เดียวกัน). `take_handed` รับผลจาก `Mailer` → `Came::Sent`: `delivered` แล้ว `Refresh` account นั้น (สำเนาใน Sent ของ server
    มาแทนตัวแทนที่ file ไว้ตอนส่ง; account ไม่มี Sent → notice ว่าส่งแล้วแต่ไม่มีสำเนาเก็บไว้) / `not_delivered(error.failure())` และ `Refresh` เมื่อ `wants_sign_in`
    (sync ของ account ตรวจ sign-in เอง: SMTP ที่ไม่รับรหัสไม่ได้แปลว่า IMAP ไม่รับ); `Came::Filed`: `copy_filed` แล้ว `Refresh` /
    `copy_not_filed` (ทิ้งแล้ว → notice "“…” was sent, but its copy couldn’t be kept in Sent on the server. …"). `start_due`: `send_due` →
    ฉบับที่ออกเดินทางแล้ว undo ไม่ได้ notice ของมันจึงปิด → `start_on_their_way`: save ว่ามันกำลังไป แล้ว `Disk::note`;
    `hand_over` ให้ worker เมื่อ disk ตอบ `Done::Noted` ว่าเขียนแล้วเท่านั้น (Ore ที่ถูกตัดกลางทางจึงเปิดมาถามผู้ใช้ ไม่ส่งซ้ำเอง;
    save ที่ล้มก็ตอบ: ผู้ใช้รู้จาก `SaveFailed` แล้ว และ disk เต็มไม่ห้ามใครส่งเมล); `file_due` → `file_copy`.
    `wake_for_outbox` ปลุกหน้าต่างตอน `outbox_due` (`OUTBOX_DUE`) หลัง `poll_sync` เพราะ sync อาจเร่งเมลที่รออยู่
  - `hand_over` / `file_copy` (UI thread) — ที่ลองไม่ได้ล้มทันทีโดยไม่ถึง server: อ่านเป็นเมลที่ส่งได้ไม่ได้แล้ว (Settings เปลี่ยน)
    → `Refused`; Sent ไม่มีชื่อบน server แล้ว → `Refused` (สำเนา); `Syncs::transport` — account รอ sign-in ใหม่
    (`waits_for_sign_in`) → error นั้น (`Later`: ลองไปก็ถูกปฏิเสธ และ server นับไว้), ไม่มี transport → `Refused` ("Ore can’t
    send from … accounts yet.")
  - `Mailer` — `Workers` ต่อ account (ทีละ job, "ore-send", สร้างเมื่อ account ส่งครั้งแรก) ทำตามลำดับ: ไม่มีฉบับไหนแซง
    ฉบับก่อนจาก account เดียวกัน และ server ที่ตอบช้าหรือเงียบจน connection ยอมแพ้ (`ore_net::stream`: 60 s ต่อการอ่าน
    รวมทุกขั้นของการจับมือ TLS) ถ่วงแค่เมลของ account ตัวเอง ไม่ถ่วง account อื่น; `Job` ถือ `OutgoingMessage`, `Task`
    (`Send` | `File(ชื่อ Sent บน server)`) และ transport ของ account (ใหม่ทุก job: สร้างไม่ทำงาน); `run` บน worker: `build`
    (`Purpose::Transmission`) แล้ว `Transport::send` หรือ `file_sent`; start worker ไม่ได้ (`Workers::ask` คืน job) → job นั้น
    เป็น `Unavailable` (`Later`) ใน `handed` ครั้งถัดไป และปลุกหน้าต่าง; `is_idle` นับ job ที่ให้ไปจนผลถูกรับเข้า (`out` ต่อ
    account) ไม่ใช่แค่ worker ว่าง; test ใส่ `Servers` ของตัวเองได้ (`syncing_with`)
  - ปิด Ore (`App::close` → `finish_sending`, ก่อน save สุดท้าย) — ฉบับที่ยัง Held ไปเลย (`send_held` → `start_on_their_way`, รอ disk ด้วย `noted_by`): ไม่มีใคร
    undo ได้แล้ว และถ้ารอเปิดครั้งหน้ามันอาจออกช้าไปหลายวัน. ปิดรอผลของทุก job ที่ยังไม่กลับ (`Mailer::finish`, `Workers::wait`)
    ไม่เกิน `CLOSE_WAIT` (10 s) แล้วเก็บผล (`take_in` ตัวเดียวกับ `take_handed` แต่ไม่ `Refresh`: เปิดครั้งหน้า sync เอง) — ฉบับที่
    server รับแล้วจึงอยู่ใน Sent ไม่ใช่ "may not have been sent"; สำเนาของฉบับที่เพิ่งไป file ใน Sent ของ server ต่อในเวลาที่เหลือ
    (`file_due_copies`) ไม่รอเปิดครั้งหน้า; ที่ยังไม่กลับเมื่อหมดเวลาค้าง `Sending` → `reopened` รอผู้ใช้
- **Outbox (`features/outbox`)** — ปุ่มที่ footer ของ sidebar เฉพาะเมื่อมีสิ่งที่รอ (`waiting` → `Entry`): ฉบับที่ลองแล้วไม่ไป
  (`Phase::has_failed`) และ draft ที่ server ไม่ยอมเก็บ (`refused_drafts`), เรียงตามความเร่ง (`Kind`): ฉบับที่ไม่ได้ส่ง → draft
  ที่ไม่ได้ save (ใหม่สุดก่อน) → ฉบับที่ Ore ยังลองอยู่. ไอคอนเตือนเมื่อสิ่งแรกรอผู้ใช้ ไม่งั้นนาฬิกา, label คือจำนวนที่สำคัญสุด,
  accessible name คือทั้งหมด ("1 Unsent Message, 1 Draft Not Saved, 2 Messages Waiting to Send") → popover ของ rune-kit
  (Escape ปิด): ประโยคเดียวที่บอกสิ่งที่ทุกแถวมีร่วมกัน แล้วแต่ละแถว: หัวเรื่อง ผู้รับ เหตุผล (เวลาที่จะลองใหม่ด้วย
  `format::time_of_day`) และปุ่ม — เมล: Send Again / Try Now · Edit · Discard… · Show Sent (เฉพาะ `maybe_sent`, ซึ่งบอก
  ทั้งว่าอาจไปแล้วและเหตุผลล่าสุดของ server แม้ตอนที่ Ore ลองอีกครั้งเอง); draft: Discard… · Open. draft ที่รอเพราะต่อ server ไม่ได้ชั่วคราวไม่อยู่ในรายการ: สถานะของ account ใน sidebar บอกอยู่แล้ว และมันไป
  เองเมื่อ server กลับมา
  - state machine ของ feature: `Outbox` = `Closed` | `Open` | `Asking(Question)` (`SendAgain(id)` เมื่ออาจส่งไปแล้ว,
    `Discard(Listed)` โดย `Listed` = `Message(OutboxId)` | `Draft(MessageId)`) — Dialog ที่ Cancel เป็น default, คำถามทิ้ง draft
    บอกว่าลบจาก Drafts ของ server ด้วยหรือไม่ (มีสำเนาเก่าบน server หรือไม่); `Event::Waiting(listed)` จาก `outbox::refresh`
    ซึ่ง app เรียกทุก poll (คืนว่าเปลี่ยนสิ่งที่เห็นไหม): คำถามของสิ่งที่ไปแล้ว หรือกำลังไปอีกครั้ง จบเอง (ตอบไปก็ไม่มีผล),
    ไม่เหลืออะไรก็ปิด
  - เปิดอยู่ = คีย์ของหน้าต่างไม่ทำงาน (`Outbox::is_open`); Edit, Open และ Show Sent ปิด popover ก่อน (`Event::Leave`)
  - `OutboxHost::open_unsaved` → `composer::open(Request::Edit)` (draft ยังรอจน save ใหม่); `discard_unsaved` →
    `composer::discard_draft` ซึ่งปิด composer ที่เขียน draft นั้นอยู่โดยไม่ save ก่อนทิ้ง: ไม่มีใคร save มันกลับมา
- **บน disk** — ตาราง `outbox` (V5) เก็บสำเนาของสิ่งที่เขียนและไฟล์ของมันเอง (ออกจาก Drafts แล้ว) เขียนครั้งเดียว ต่อจากนั้นเปลี่ยน
  แค่ phase; ไป / ถูกเอาคืน / ถูกทิ้ง → ลบพร้อมไฟล์ — ยกเว้นฉบับที่สำเนายังต้อง file: แถวเดิมอยู่ต่อเป็นสำเนา (`stage`
  `copy-due` / `copy-asked`, `due` = ถึงเวลา / ขอเมื่อ, `tries`) จน file แล้วหรือทิ้ง (ไม่ต้อง migration)

## Settings และคีย์ (`features/settings`, `ore_ui::keys`, `shell/keys`)

- **`Choices`** — สิ่งที่ผู้ใช้เลือกสำหรับทั้ง app: `appearance` (System/Light/Dark), `panes` (`PaneStyle`: Separate/Joined,
  แถว Panes ใต้ Theme), `remote_content` (Ask/Load), `sender_logos`
  (ดู Avatars),
  `undo_send` (`Duration` จาก `UNDO_SEND_CHOICES`: 0, 5, 10, 20, 30 s), `single_keys`, `unread_badge`, `notify_new_mail`
  (ดู เมลใหม่), `inbox_tabs` (ดู แท็บของ Inbox); เปลี่ยนทีละ `Choice`
  ผ่าน `SettingsHost::make_choice` → `App::make_choice` เปลี่ยนค่าแล้วส่ง `Preference::Choice` ให้ worker เก็บ;
  มีผลทันทีที่ที่ใช้มัน (reader อ่าน `remote_content`/`single_keys` ผ่าน `ReaderHost`, outbox อ่าน `undo_send` ตอนส่ง)
- **ไอคอนของ app (`app/icon`)** — Dock บน Mac, taskbar บน Windows นับเมลที่ยังไม่อ่านใน inbox เท่ากับ All Inboxes ขณะ
  `unread_badge` เปิด (หัวข้อ Dock/Taskbar ในหน้า General; Linux ไม่แสดงอะไรบนไอคอน จึงไม่มีหัวข้อนี้); `on_window` ส่ง
  `WindowHandle` ทุกครั้งที่ระบบสร้างหน้าต่าง แล้ว `App::poll` บอกไอคอน (`Taskbar`) เฉพาะเมื่อจำนวนเปลี่ยน พร้อมคำที่ screen reader อ่าน
- **default mail app (`settings/mail_app`, `app/mail_app`)** — เฉพาะ Mac: แถว System › Default mail app บอก app ที่เปิดลิงก์
  `mailto:` และปุ่ม Make Ore Default
  - `MailApp` = คำตอบล่าสุด (`Handler`: Ore / Other(ชื่อที่ Finder แสดง) / Nothing) + `Lookup` (Stale/Pending/Current) +
    `Asking` (Idle/Waiting/Failed(why)/Unable(why)); `step(Event) -> Effect`: `Seen(true)` ขณะ Stale → `LookUp`;
    ออกจากสายตา (`Seen(false)`) หรือกลับมาหน้าสุด (`Returned`, จาก `on_focus`) → Stale; `Ask` → `Claim`; คำตอบของการขอ
    → Stale อีกครั้ง เพื่ออ่านจากระบบแทนการเดา (คนอาจปฏิเสธ dialog ของ macOS); `Unsupported` → Unable ไม่มีปุ่มอีก;
    Failed บอกจนกว่า `Found` จะได้ app อื่นจากที่รู้ตอนล้ม (คนหรือ settings ของ app อื่นเลือกใหม่แล้ว → Idle) — ไม่งั้นคำว่า
    "Couldn’t make Ore the default…" ค้างข้างเครื่องหมายถูกตลอด run; เมื่อ Ore เป็น default แถวบอก "Email links open in Ore."
    พร้อมเครื่องหมายถูกเสมอ ไม่ว่ามาทางไหน แม้ copy ที่ขอเองไม่ได้ (Unable)
  - ไม่เก็บข้าม launch: ระบบถือคำตอบ และ app อื่นเปลี่ยนได้ลับหลัง Ore
  - `DefaultMailApp` (app): lookup บน worker ของมันเอง (`rune::task::serve`; เริ่มไม่ได้ = ไม่มีแถว), future ของ
    `AppHandle::register_url_scheme("mailto")` ที่ `poll` ถามด้วย waker ของหน้าต่าง (`Wake::task_waker`), `is_settled`
    ให้ `--settle` รอคำตอบ; `LaunchServices` (macos.rs) ใช้ `NSWorkspace::URLForApplicationToOpenURL` (objc2 ที่ bind เป็น
    safe จึงไม่มี unsafe) เทียบ path ของ bundle ไม่ใช่ bundle id (build อื่นของ Ore ไม่นับ)
  - Windows/Linux ไม่มีแถว: Rune ถามไม่ได้ว่า app ไหนเปิดลิงก์ และบน Windows การเขียน `HKCU\Software\Classes\mailto`
    ไม่ชนะ UserChoice ที่ผู้ใช้เลือกไว้ จึงบอกว่า "เป็น Ore แล้ว" ไม่ได้แน่นอน — รอ installer ลงทะเบียน Ore กับระบบ
  - headless ไม่แตะระบบ: scene `settings-mail-app` ใช้ `DemoLinks` (Mail จน Ore ขอ)
- **theme** — `App::poll` บอกหน้าต่างด้วย `tx.set_color_scheme` เฉพาะเมื่อเปลี่ยน (`window_appearance`), ส่วน view ตัดสินเองว่ามืดไหม
  (`Appearance::is_dark(cx.system_dark())`) เพราะบาง platform บังคับ scheme แล้ว `system_dark` ไม่ตาม
- **panel** — `Settings { state: Closed { last } | Open { page } }`: เปิดคืนที่หน้าเดิม, `show` ได้เฉพาะตอนเปิด; rune-kit `Dialog`
  640×560 มี tab (`SegmentedControl::as_tabs`, `scrolls(false)`: สี่หน้าพอดี panel เสมอ จึงไม่เลื่อนข้าง และขอบของร่องไม่ถูก
  clip) เหนือหน้าที่ scroll ได้ แต่ละหน้า key ของตัวเองจึงเปิดที่บนสุด; เปิดด้วยปุ่ม gear ที่ footer ของ sidebar หรือ ⌘,
  (`settings::OPEN`); ระหว่างเปิด คีย์ของหน้าต่างไม่ทำงาน
- **คีย์: ตารางเดียวต่อเจ้าของ** — แต่ละ feature มีตาราง `[(Action, Keys)]` ของตัวเอง (`triage::KEYS`, `answer::KEYS`,
  `conversation::EXPAND_ALL`/`COLLAPSE_ALL`, `composer` `keys::KEYS`, หน้าต่าง `WINDOW`/`TABS`/`VIEW`/`LIST`) ที่ใช้ทั้ง
  - อ่านคีย์: `Keys::matches(Press, tx)` — คีย์เดี่ยวเทียบกับ `Press::single` (ตัวที่พิมพ์บน layout ใดก็ได้ เป็น `None` เมื่อคีย์เดี่ยว
    ปิดอยู่ มีที่พิมพ์ หรือกด ⌘/Ctrl/⌥), chord เทียบด้วย `Chord::matches_tx`
  - tooltip และเมนู: `Keys::hint(single_keys)` — คีย์เดี่ยวเมื่อเปิดอยู่ ไม่งั้น chord แรก เขียนแบบที่ระบบเขียน (`Chord::label`:
    ⇧I บน Mac, Shift+I ที่อื่น) เพราะ `MenuItem::shortcut` ของ rune-kit แสดงข้อความตามที่ให้ ส่วนปุ่มรับได้ทั้งสองแบบ; ปุ่มที่ไม่มี
    คีย์เดี่ยวก็อ่านจากตารางคีย์ ไม่เขียนเอง (Save ของ editor ปฏิทิน = `keys::SAVE`)
  - หน้า Shortcuts: `reader::shortcuts()`, `composer::shortcuts()`, `shell::shortcuts()` รวมเป็น `SettingsHost::shortcuts`
    แสดงด้วย rune-kit `Keybind` ตามชื่อคีย์ของ platform (`Chord::keycaps_on`); คีย์เดี่ยวจางลง (`KeybindVariant::Ghost`) เมื่อปิด;
    แต่ละบรรทัด key ด้วยชื่อกลุ่ม + ชื่อ (`settings-shortcut-{group}-{does}`) เพราะสองกลุ่มมีชื่อซ้ำได้ (Actual Size ของ
    Calendar กับของ View) — key ซ้ำ rune ไม่เตือนเพราะไม่ใช่พี่น้องกัน และ test ที่หาด้วย key จะเจอแค่อันแรก
  - คีย์ ⇧⌘B ของ sidebar rune-kit อ่านเอง (`shell::is_sidebar_toggle`) ก่อนอย่างอื่น ตารางมีไว้ให้ Settings แสดง; test ตรวจว่าคีย์ที่แสดง
    คือคีย์ที่ rune-kit อ่าน และไม่มีคีย์ไหนทำสองอย่าง
- **คีย์สองตัวแบบ Gmail (`ore_ui::keys::Lead`)** — `Keys::then(lead, key)` (g then i, * then u): state machine
  `Lead { Idle | Waiting { key, since } }`, `step(typed, now, leads) -> Led { Waits | Key { lead } }`; lead รอคีย์ถัดไปไม่เกิน
  `LEAD_WAIT` (1.5 s) แล้วปล่อยเสมอ ไม่ว่าคีย์นั้นจะเป็นอะไร; `Press::led` คือ lead ที่รอคีย์นี้อยู่ และ `Keys::matches` ต้องการ lead
  ตรงกัน (i หลัง g ไม่ใช่ Move to Inbox); อ่านเฉพาะครึ่งเมล (ปฏิทินมี g ของตัวเอง); Settings แสดง "G then I"; test ตรวจว่า lead
  ไม่เป็นคีย์เดี่ยวของอะไรในครึ่งเดียวกัน. ตาราง `GO` (g i/s/t/d/a → All Inboxes, Flagged, All Sent, Drafts ของ account ที่แสดงหรือ
  account แรก, All Mail) และ `PICK` (* a/n/r/u/s/t); j/k (Older/Newer, `message_list::move_on`) แยกจาก ↓/↑ (Next/Previous ที่เลือก
  ทีละแถวแบบ list ของระบบ); x, o/Return, u/Escape, z/⌘Z, ? (Settings › Shortcuts); composer ส่งด้วย ⌘Return (Gmail) หรือ ⇧⌘D
- **ลำดับใน `shell::on_key`** — sidebar → (มีอะไรถามหรือ Settings เปิดอยู่ `keys::asking`: จบ — รวมเมนูของปฏิทินและ
  Go to Date… ที่เปิดอยู่ `CalendarHalf::is_asking`) → ขณะผู้ใช้อยู่ในปฏิทิน (`App::half`) ตารางของปฏิทิน (`calendar::keys::command_for`) ก่อน
  และคีย์ที่ปฏิทินมีเป็นของมันเท่านั้น แม้จะไม่ได้ทำอะไร (⌘+ ที่สุดแล้วไม่ไปขยายตัวอักษรของเมลที่ซ่อนอยู่) → ตารางของหน้าต่าง
  เฉพาะ action ที่ทำงานในครึ่งนั้น (`Action::works_in`: Get Mail, ผู้ช่วย, ขนาดตัวอักษร และคีย์ของ list เป็นของครึ่งเมล; New Message,
  Search, Undo, Settings, แท็บ, สลับครึ่ง, sidebar ทำงานทั้งสองครึ่ง; New Message, Search, Settings และ `VIEW` ทำงานแม้มีที่พิมพ์;
  ที่เหลือไม่) → ระหว่างพิมพ์: ของ field → ขณะครึ่งเมลแสดง `reader::on_key`
- **Escape ของ list** — Close Message (`LIST`, `message_list::close` → `Choice::Close`) ได้ Escape หลังทุกอย่างที่อยู่หน้ามัน:
  การลากที่กำลังลาก (Rune กิน Escape ที่ยกเลิกการลาก divider ก็คืนที่เดิมโดยข้อความยังเปิด), popover/dialog/Settings
  (`keys::asking`), ช่องค้นหา (ล้างก่อน ว่างแล้วออกจากช่อง Escape ถัดไปจึงถึงหน้าต่าง), แล้วจึงปิดข้อความ; ครึ่งปฏิทินมี
  Deselect Event ของตัวเอง. ไม่อยู่ใน menu bar (แบบ Deselect Event) แต่อยู่ในหน้า Shortcuts
- **แท็บ (`TABS`)** — คีย์ของ browser: ⌘T แท็บใหม่, ⌘W ปิดแท็บ เหลือแท็บเดียวจึงปิดหน้าต่าง (`App::close_current`), ⌃Tab / ⌃⇧Tab
  แท็บถัดไป/ก่อนหน้า
- **สลับครึ่ง** — ⌃⌘1 / ⌃⌘2 (Show Mail / Show Calendar) บน Mac แบบ Swift; ที่อื่นเป็น Alt+1 / Alt+2 เพราะ ⌃⌘ เหลือ Ctrl
  ซึ่ง Ctrl+1–5 คือ view ของปฏิทิน (`mac_or`); Search (/ ⌘F) ไปที่ช่องค้นของครึ่งที่แสดง (ของปฏิทินอยู่หัว sidebar: sidebar ที่ซ่อนอยู่เปิดก่อน)
- **ขนาดตัวอักษร** — ⌘+ (และ ⌘= ซึ่งคือ ⌘+ ที่ไม่ได้กด Shift บนคีย์บอร์ด US; chord บนตัวอักษรที่ต้องกด Shift ตรงกันทั้งกดและ
  ไม่กด Shift), ⌘-, ⌘0; ทำงานจากช่องค้นและ composer ด้วยแบบเดียวกับ menu bar เพราะ field ไม่ได้ใช้คีย์เหล่านี้
- **chord เฉพาะ Mac** — `on_mac(chords)` (const) คืน chord บน Mac และไม่มีที่อื่น: ⌃⌘A/⌃⌘I บน Windows/Linux จะเหลือ Ctrl+A
  (เลือกทั้งหมด) และ Ctrl+Alt+ลูกศรเป็นคีย์เปลี่ยน workspace ของ desktop; `mac_or(mac, elsewhere)` (const) ให้ chord อื่นแทน
  นอก Mac (หน้าก่อน/ถัดไปของปฏิทิน ⌥⌘← / ⌥⌘→ เป็น Ctrl+PgUp / Ctrl+PgDn, สลับครึ่ง ⌃⌘1 เป็น Alt+1)
- **ทดสอบว่าคีย์ไม่ชนกัน** — ต่อครึ่ง: ครึ่งเมลคือทุกกลุ่มยกเว้นของปฏิทิน, ครึ่งปฏิทินคือของปฏิทิน + ของหน้าต่างที่
  `works_in(Calendar)` + ของ composer; chord เทียบด้วย `Chord::same_keys` บน platform นี้ (⌘ กับ Ctrl เป็นคีย์เดียวกันนอก Mac)

### Menu bar (`shell/menus`)

- **รายการมาจากตารางคีย์** — แต่ละเจ้าของบอกสิ่งที่ตัวเองทำได้ตอนนี้เป็น `Offer<C> { command, title, keys, enabled }`:
  `reader::offers(host)` (สี่กลุ่ม: ตอบ, ย้าย, mark, เปิด/ยุบ; สั่งด้วย `reader::act`), `composer::offers(host)` (Send, Attach,
  Discard, ไปที่ field; `composer::run`), หน้าต่าง `keys::offer(s, action)` (Settings…, Check for Updates… / Restart to
  Update (`Action::Updates` ไม่มีคีย์), sidebar, New Message, Search,
  Choose All, Bigger/Smaller Text เมื่อยังมีขั้นให้ไป, Actual Size เมื่อไม่ได้อยู่ที่ 100 %)
  — ชื่อตามสิ่งที่จะทำ (Unflag เมื่อทุกข้อความติดธงแล้ว, Not Junk ใน Junk, Delete Forever… ใน Trash, Show/Hide Sidebar) และเปิด
  เฉพาะเมื่อจะทำอะไรจริง (Mark as Read เมื่อมีข้อความที่ยังไม่อ่าน, Move to… เมื่อมีที่ให้ย้าย, Send เมื่อปุ่มส่งกดได้)
- **`menus::bar(s) -> Vec<Menu>`** — จัดเป็นเมนูตามลำดับของ Mac และตามครึ่งที่แสดง (แบบ `WindowCommands` ของ Swift) คีย์ที่
  มีความหมายต่างกันในสองครึ่ง (⌘+, ⇧⌘N, ⌘N) จึงมีรายการเดียวให้สั่ง: เมนู Ore (ต่อจาก About: Check for Updates… หรือ
  Restart to Update เมื่อมีตัวใหม่ที่ดาวน์โหลดแล้ว เฉพาะ copy ที่อัปเดตตัวเอง, ─, Settings…), File (ครึ่งปฏิทิน:
  New Event ⌘N, New Message ไม่มีคีย์ — `keys::offer` ทิ้งคีย์ที่ `calendar::keys::takes` บอกว่าเป็นของปฏิทิน — ─, Save Event;
  แล้ว Attach / Discard ของ composer), Edit (ต่อจาก
  "selectAll:"), View (Show Mail, Show Calendar, เส้นคั่น, [ครึ่งปฏิทิน: Day…Schedule, เส้นคั่น], sidebar, ผู้ช่วย (เฉพาะครึ่งเมล), เส้นคั่น,
  Bigger/Smaller Text/Actual Size หรือ Zoom In/Zoom Out/Actual Size ของชั่วโมง, เส้นคั่น, Next Tab, Previous Tab), แล้วครึ่งเมล: Mailbox (Get All New Mail) +
  Message (Send และของ reader); ครึ่งปฏิทิน: Calendar (Go to Today, Go to Date…, ─, Previous/Next ตาม view เช่น "Next Week",
  ─, Refresh Calendars) + Event (Open Event, Edit Event, Duplicate Event, Join, Email Guests…, คำตอบ, ย้าย 15 นาที / หนึ่งวัน, Delete) + Message ที่มีแค่ Send เพราะ composer ลอยอยู่เหนือทั้งสองครึ่ง (Swift เป็น
  หน้าต่างของมันเอง); File มี New Tab และ Close Tab (Close Window เมื่อเหลือแท็บเดียว);
  Window เป็นของระบบ; รายการ `Does { Window | Reader | Calendar | Composer }` สั่งผ่าน `menus::run`;
  ระหว่าง `keys::asking` เปิดเฉพาะของ sidebar เหมือนคีย์
- **`MenuBar`** — `App::poll` คำนวณ bar ทุกครั้งแล้ว `set_menu` เฉพาะเมื่อเปลี่ยน; `Unsupported` (Linux) เลิกถือ handle,
  `NotRunning` ลองใหม่ครั้งหน้า; ไม่ attach บน Windows ที่จะกลายเป็นแถบเมนูใต้ title bar
- **คีย์ของรายการ** — `Keys::menu_key()` คือ chord แรก (ไม่ใช่คีย์เดี่ยว ที่ปิดได้) แปลงด้วย `Chord` → `rune::Shortcut`;
  `MenuItem::keys_first`: หน้าต่างเห็นคีย์ก่อน (field ที่พิมพ์, composer, `shell::on_key`) รายการทำงานเมื่อไม่มีใครรับ หรือเมื่อถูกเลือก
- **ทดสอบ** — headless Rune ตรวจและ dispatch เมนูทุก platform: id ของรายการคือ `Debug` ของ `Does` จึงไม่ซ้ำ และ script สั่งได้
  (`{"t":0.5,"menu":"Reader(Run(ToggleFlag))"}`); test ตรวจ layout, enabled, ชื่อตาม state, การเลือก และว่าคีย์ในเมนูคือคีย์ที่
  Settings แสดงและไม่ซ้ำกัน

## Accounts (`ore_core::account`, `store/accounts.rs`, `settings/accounts`, `app/accounts`)

- **domain** — `Account::edit(AccountEdit)` (Nickname, DisplayName, Aliases, Signature) บอกว่าเปลี่ยนจริงไหม;
  `read_aliases(text)` แยกด้วย `,` `;` หรือขึ้นบรรทัด, ข้าม address ของ account เองและที่ซ้ำ (`same_email`), เก็บ
  ข้อมูลเดิมของ alias ที่ยังอยู่, คืน `Err` พร้อมรายการที่ไม่ใช่ address ตามที่พิมพ์; `listed_aliases(listed)` ทำความสะอาดรายการ
  จาก server แบบเดียวกัน (trim, ข้าม address ของ account เอง ที่ซ้ำ และที่ไม่ใช่ mailbox)
- **`MailStore`** — `edit_account` (จด journal เมื่อเปลี่ยน), `list_senders(id, listed)` (aliases = ที่ server list ตอนนี้, จด
  journal เมื่อเปลี่ยนเท่านั้น), `move_account(id, position)` (จด account ทุกตัวที่ย้ายที่,
  เรียง mailbox ใหม่ตามลำดับ account), `remove_account` (เอาเมล, draft, outbox, index, threads และ mailbox ของมันออก;
  journal จดเป็น `None` = ลบ พร้อมเมลและ outbox ทุกอัน), `pending_work(id)` = สิ่งที่มีแค่ในเครื่องนี้ (`unsent`, `drafts` ที่
  server ยังไม่มีอย่างที่ save ล่าสุด, `changes`)
- **Settings › Accounts** — `Accounts { view: List | Account(Editor), sorting }`: รายการเป็น rune-kit `SortableList`
  (ลากที่ grip — ส่วนที่เหลือของแถวกดเปิดหน้า account, ⌥↑/⌥↓ บนแถวที่ focus) → `SettingsHost::move_account`;
  แถวของ account ที่รอ sign in (`SettingsHost::sync_status` → `Status::waits_for_sign_in`) บอก "Needs to reconnect" สีเตือน
  แทน address; หน้า account เปิดด้วย section Sign-In สำหรับ account ที่มี `Reconnection`: แถว Password หรือ
  "{Google|Microsoft} Account" บอกวิธี sign in (หรือเหตุผลที่ server ไม่ให้เข้า + "Reconnect to keep this account up to
  date." สีเตือน, key `settings-account-sign-in-detail`) + ปุ่ม Reconnect… (`settings-account-reconnect` →
  `SettingsHost::reconnect`) ที่ใช้ได้เสมอ เผื่อผู้ใช้เปลี่ยนรหัสหรือถอนสิทธิ์ Ore ก่อน server ปฏิเสธ;
  หน้า account มี `TextEdit` ของแต่ละช่อง ชื่อและ signature ส่ง `edit_account` ทุกครั้งที่พิมพ์ (ชื่อ trim, signature ตามที่พิมพ์);
  aliases ไม่ส่งระหว่างพิมพ์ — `keep_aliases` ส่งเมื่อออกจากช่อง (blur, รวมถึงช่องถูกเอาออก), กด Return, กด Back (`leave`),
  เปลี่ยนแท็บ (`panel::show`), ปิด panel (`settings::close` ซึ่ง `Dialog::on_close` และ `App::close_settings` ใช้) หรือ
  ออกจาก Ore (`App::close` เรียก `close_settings` ก่อน `composer::leave_all`) และส่งเฉพาะเมื่อทุกรายการเป็น address และต่างจากที่
  account มีอยู่ — ไม่งั้นช่องที่ลบหมดเพื่อพิมพ์ใหม่หรือ address ที่พิมพ์ไปครึ่งเดียวจะเป็น "alias ที่เอาออก" ให้ `follow_accounts`
  ย้าย composer ที่เขียนจาก alias นั้นไป address ของ account ถาวร (save draft + "From Address Unavailable"); ที่ไม่ใช่
  address ไม่เก็บเลย คำเตือนแสดงเมื่อออกจากช่องหรือกด Return และหายเมื่อพิมพ์จนทุกรายการเป็น address (account ที่ server list address เอง
  — `Provider::lists_senders` — แสดง Also Send As แบบอ่านอย่างเดียว พร้อมบอกให้เพิ่มหรือ verify ที่ settings ของ provider); Remove… นับ `pending_work` ตอนถาม
  (`Editor::removing`) แล้ว `Dialog` ที่ Cancel เป็น default ตามที่ `Provider::revocation()` บอก: `None` → Remove Account
  (`Removal::Here`), `OnRequest` (Gmail) → + Remove and Revoke Access (`Removal::Revoking`: "Revoking access also signs Ore
  out of … on your other computers."), `ByPerson(page)` (Outlook: ส่วนตัว → account.live.com/consent/Manage, ที่ทำงาน →
  myapps.microsoft.com) → + Remove and Open App Permissions (ลบแบบ `Here` แล้ว `SettingsHost::open_link(page)`: "Ore keeps
  its access to … until you remove Ore from that account’s app permissions, …"); ปิด panel หรือเปลี่ยนหน้า → กลับไปที่รายการ, account ที่หายไป →
  แสดงรายการ
- **app** — `App::remove_account(id, removal, now)`: จำแถวที่จะเลือกแทน (นับเฉพาะแถวที่อยู่ต่อ + แถวที่เลือก) → `composer::account_removed`
  (ที่เขียนจากมันย้ายไป account ที่เหลือ, ที่เตรียมตอบ/แก้เมลของมันปิด — ดูเขียนเมล) ก่อนลบจาก store → `CalendarStore::remove_account`
  ทันที (ปฏิทินออกจากไฟล์ใน save เดียวกับเมล และ save นั้นทำให้ disk thread `scrub`) → ลืม secret (`Revoking` →
  `Keys::forget_and_revoke`, ดูรหัสผ่าน; id อยู่ในรายการ secret ที่ต้องลืมแล้วตั้งแต่ store ลบ) → logo ทั้งหมด → `History::forget`
  การเปลี่ยนที่ไม่เหลืออะไรให้เอาคืน แล้วปิด notice ของมัน → `Arrangement::forget` (ว่า account เคยปิดไว้) → refresh Outbox →
  scope ที่เป็น mailbox ของมันไป All Inboxes ไม่งั้น `Event::Changed { fallback }`; body ที่ cache ไว้และผลของเมลที่กำลังส่ง
  ไม่ต้องทำอะไร: id ของเมลและ outbox ไม่เคยใช้ซ้ำ store จึงข้ามผลของ id ที่ไม่รู้จัก

### เพิ่ม account และ sign in ใหม่ (`ore_core::adding`, `ore_sync::sign_in`, `features/accounts`, `app/signing_in`)

ไม่มีอะไรถูกเก็บจนกว่าการ sign in จะถูกรับ: sign in ก่อน แล้วจึงเก็บรหัส (หรือ refresh token) และเพิ่ม account

- **domain (`adding`)** — `read(&Entered, &MailStore) -> Result<Trial, Problem>`: iCloud Mail (`Kind::Icloud`, ชื่อและ
  ที่อยู่ `@icloud.com`/`@me.com`/`@mac.com` + app-specific password), Gmail (`Kind::Gmail`: ที่อยู่ใดก็ได้รวม Workspace + app
  password ที่ตัดช่องว่างออก, `Servers::gmail` = imap.gmail.com 993 / smtp.gmail.com 465 TLS ด้วยที่อยู่เต็ม, account ใหม่เป็น
  `Provider::GmailImap` + `Organization::Labels`) หรือ Other Mail Server (`Kind::Imap`: host, port,
  TLS/STARTTLS, username ของ IMAP และ SMTP); `Problem { field, why }` บอกช่องแรกที่ต้องแก้ (ที่อยู่เต็ม, ยังไม่มีใน Ore,
  host เป็นแค่ชื่อ server, port เป็นเลข port); `Trial` = server ที่จะลอง + username ที่ลองตามลำดับต่อ server (iCloud: IMAP ลองชื่อหน้า
  `@` ก่อน, SMTP ลองที่อยู่เต็มก่อน); `Trial::renewing(account)` ลอง server ที่ account ใช้อยู่ด้วย username ที่มันรับแล้ว;
  `Reconnection::of(account)` = ทางเดียวที่บอกว่า account sign in ใหม่อย่างไร: `Password(Trial)` หรือ `Web(Renewal)`, ไม่มีสำหรับ
  account ที่ไม่มีอะไรให้ Ore เก็บ (sheet, sidebar, Settings และ reader ใช้ตัวนี้ตัวเดียว);
  `Trial::account(id, servers)` = account ใหม่พร้อม username ที่ server รับ; `why_not(NotSignedIn)` = ประโยคที่บอกว่า server
  ไหนไม่รับเพราะอะไร (iCloud: เตือนเรื่อง app-specific password; Gmail: app password และ IMAP ที่ผู้ดูแล Workspace ปิดได้); `MailStore::fresh_account_id(random)` = id สุ่ม 63 bit ที่ไม่ซ้ำ
- **domain ของเว็บ (`adding::web`)** — `Service::Google | Microsoft` (`Service::of(provider)`: Gmail, Microsoft),
  `signed_in(id, provider, email, name)` = account ใหม่ (Gmail + `Organization::Labels` หรือ `Microsoft(Directory)` +
  `Folders`, ชื่อจาก service ไม่มีก็ใช้ชื่อหน้า `@`); `Directory::of_tenant(tenant)` = `Personal` เฉพาะ tenant ที่ account
  ส่วนตัวของ Microsoft ใช้ร่วมกัน, tenant อื่นหรือไม่รู้ → `Organization`; `already_in(store, email)` = account
  ที่มีอยู่แล้ว (รู้ได้หลัง sign in เท่านั้น เพราะ service เป็นคนบอกว่าใคร); `Renewal { service, account, email }` + `mismatch`
  (sign in เป็น account อื่น → ประโยคบอกให้ใช้ account ของมันเอง); `WebSignIn::Add(Service) | Renew(Renewal)` (`service`,
  `hint` = address ของ account ที่ sign in ใหม่, `mismatch`); `Offer::Password(Kind) | Web(Service)`, `Offer::ALL` = iCloud
  Mail, Gmail, Outlook, Other Mail Server; `Offer::instead` = อีกทางเพิ่มเมลเดียวกัน (Gmail บนหน้า Google ↔ app password)
- **sign in (`ore_sync::sign_in`)** — IMAP ก่อนแล้ว SMTP, แต่ละ server ลองทีละ username: ถูกปฏิเสธ → username ถัดไป,
  อย่างอื่น (ไปไม่ถึง, คำตอบที่ไม่เข้าใจ) → จบเลยเพราะ username อื่นไม่ช่วย; connection ที่ sign in แล้ว LOGOUT/QUIT อย่างสุภาพ
  — worker ของ account ต่อเอง
- **sheet (`features/accounts`)** — `Sheet { state: Closed | Open(Box<Form>) }`; `Form` ถือ `purpose` (`Add(Offer)` |
  `Renew { account, trial }` | `SignInAgain(Renewal)`), ช่องที่กรอก และ `phase` (`Entering(Option<Said>)` | `SigningIn` |
  `InBrowser(Browser)`, `Browser` = `Opening` | `Opened(page)` | `Unopened { page, why }`); `step(&mut Sheet, Event) ->
  Effect`: `Add`/`Renew`/`Pick`/`Instead`/`Secure`/`Edited`/`Submitted`/`PageOpened`/`Cancel`/`SignedIn` → `None` |
  `SignIn(Attempt)` | `StopSigningIn`; `Attempt::Password { trial, password, renewing }` | `Web(WebSignIn)`. Gmail และ
  Outlook ไม่ถามอะไร: ปุ่ม Sign In with Google…/Microsoft… → `InBrowser(Opening)`, browser เปิดหน้าแล้ว → ลิงก์ Open
  Google’s/Microsoft’s Page Again, เปิดไม่ได้ →
  callout บอกเหตุผล + ลิงก์ให้เปิดเอง; ระหว่างรอ ตัวเลือกชนิดอื่นถูกปิด; `offers(host)` ตัด service ที่ host sign in ไม่ได้
  (`AccountsHost::signs_in_on`) ออกจากทั้ง sheet และ welcome แต่ให้ทางอื่นของมันแทนถ้ามี (Gmail → app password); segment ของ
  Gmail เป็นทางใดทางหนึ่ง (เลือก segment ซ้ำคงทางที่เลือกไว้), ลิงก์ Use an App Password Instead / Sign In with Google Instead
  (`Event::Instead`) สลับโดยเก็บสิ่งที่พิมพ์ไว้. หน้าตา (`sheet.rs`): body ทุกแบบเปิดด้วย guide — mark บน tile
  (`ore_ui::widgets::glyph_tile` ตัวเดียวกับของ welcome; `KEY` รหัส, `LOCK` หน้าของ service, `MAIL` server อื่น) ข้างหัวเรื่อง
  (วิธี sign in หรือ address ของ account ที่ต่ออายุ) + คำอธิบาย + ลิงก์ที่ช่วย (Create an App(-Specific) Password…, Open …’s
  Page Again); ต้นแถวปุ่มเป็นสิ่งที่รอระหว่างรอ ไม่งั้นลิงก์ Instead (ถ้ามี); body เลื่อนได้ (`body_scrollable`) ปุ่มอยู่กับที่
  เพราะ form ของ server อื่นสูงกว่าหน้าต่างเล็กสุด. Sign In/Save หรือ Return อ่าน form (`Form::read` ผ่าน `adding::read`) ก่อน step: ไม่ผ่าน →
  `Said::Field(problem)` ใต้ช่องนั้น, ผ่าน → `SigningIn` (ช่องรอ, Cancel = เลิกรอ); server ไม่รับ → `Said::Servers(why)` เหนือปุ่ม;
  แก้ช่องใดก็ล้างสิ่งที่บอกไว้; account ที่ถูกลบระหว่าง sheet ถามรหัส → sheet ปิด (`refresh`). label อยู่คอลัมน์ข้างช่อง
  (`LABEL_WIDTH` พอสำหรับ "App-Specific Password"), รหัสใน secure field กลายเป็น `Secret` เมื่อส่ง
- **ทางเข้า** — หน้า welcome (`accounts::welcome`) แทนทั้งหน้าต่างเมื่อเมลเปิดแล้วไม่มี account: ปุ่มต่อ `Offer`;
  ปุ่ม Add Account (ไอคอน `ADD_ACCOUNT`) ที่ footer ของ sidebar ข้าง Settings; Settings › Accounts มีการ์ด Add Account ใต้
  รายการ (`SettingsHost::add_account`); Reconnect… (ป้ายเดียวทุกจุด ไม่ว่าจะเปิด Password Required หรือ Sign In
  Required): กุญแจข้างชื่อ account ใน sidebar ของเมลและของปฏิทินกดได้เมื่อ account รอ sign in และมี `Reconnection`
  (`SidebarHost::reconnect`, `CalendarHost::reconnect`), Reconnect… ในหน้า account ของ Settings (`SettingsHost::reconnect`) และใน
  callout ของ reader (`ReaderHost::reconnect`); account ที่ sign in บนหน้าของ service ได้ Sign In Required จากทางเข้า
  เดียวกัน (`accounts::renew` ตาม `Reconnection::of`); sheet ทับ Settings และ Esc ปิดแค่ sheet
- **app (`app/signing_in`)** — `SignIns`: ทุก `Attempt` ได้ worker ของตัวเอง (`rune::task::spawn("ore-sign-in")`) ที่ sign in
  ผ่าน `Outside.sign_in: Arc<dyn SignIn>` (`Network` = `ore_sync::sign_in` กับ `Credentials::given`; `Nowhere` ใน demo,
  scene และ test ที่ไม่แตะ server ของใคร) แล้ว `Keychain::write` เมื่อ server รับ; ผลกลับทาง channel + `Wake` พร้อม ticket;
  `awaited` = ticket ที่ sheet รอ (Cancel ล้างมัน), `out` = ผลที่ยังไม่มา (`is_settled` รอจนครบ). `take_signed_in` ใน `poll`:
  - account ใหม่ที่ sheet รอ → `MailStore::add_account` (ไปลง disk ทาง `take_changes` ตามปกติ) แล้ว `Syncs::follow` เริ่ม
    worker ของมันใน poll ถัดไป; เพิ่มไม่ได้ → ลืมรหัสแล้วบอกบน sheet
  - account ใหม่ที่ถูก Cancel แต่ server รับไปแล้ว → `Keys::forget` (connection ที่ทำไปแล้วยกเลิกกลางทางไม่ได้)
  - รหัสใหม่ของ account ที่มีอยู่ → `refresh_account` (`Event::Refresh`: `SignedOut`/หยุดพักเพราะ `SignInRefused` ลองทันที
    ด้วยรหัสที่เพิ่งเก็บ เพราะ `Credentials` อ่าน keychain ทุก connection) — แม้ Cancel ไปแล้ว รหัสที่ server รับคือรหัสที่ผู้ใช้ให้
  - ไม่ผ่าน → ประโยคจาก `why_not` (หรือเก็บรหัสไม่ได้) ไปที่ sheet เฉพาะเมื่อ sheet รอผลนั้น
- **app บนหน้าของ service (`app/signing_in/web`)** — `Outside.on_web: Arc<dyn OnWeb>`: `offers(service)` และ
  `sign_in(service, hint, ready)` ที่ block บน worker — ส่ง `Page { address, stop }` ให้ `ready` ก่อนรอผู้ใช้; `Browser` ใช้
  `ore_oauth::SignIn` กับ client ของ service ใน `Clients` (`ORE_GOOGLE_CLIENT_ID` + `ORE_GOOGLE_CLIENT_SECRET` ถ้า Google ให้,
  `ORE_MICROSOFT_CLIENT_ID`) ตอนเริ่ม หรือตอน build (ไม่มี → ไม่ offer service นั้น) แล้วถามว่าใคร sign in: Google ตาม ID
  token, Microsoft ตาม `graph::who`; `Nowhere` (demo, scene) offer แต่ sign in แล้วบอกว่า run นี้ไม่ไปถึง service. worker ส่ง
  `Report::Page` แล้ว `Report::Signed`; หน้าของ ticket ที่ sheet รอ → `tx.open_url_then` แล้ว `accounts::page_opened`
  (callback เช็ก ticket อีกครั้ง), `Stop` เก็บไว้ให้ Cancel; หน้าของ sign in ที่ถูก Cancel แล้ว → หยุดทันที. การหยุดต่อไปยัง
  loopback บนเครื่อง จึงทำบน worker. renew: เช็ก `mismatch` ก่อนเขียน keychain (sign in เป็นคนอื่นไม่ทับของ account นี้);
  เพิ่ม: `already_in` บนหน้าต่าง → ลืม refresh token ที่เพิ่งเก็บแล้วบอกบน sheet — ไม่ revoke เพราะการ revoke ของ Google
  จบ grant ทั้งหมด รวมของ account ที่มีอยู่แล้ว

## ปฏิทิน (`ore-calendar`)

domain ของปฏิทินแยกจากเมล (crate ของตัวเอง ใช้ `ore-core` แค่ `AccountId`) เพราะคนละเรื่องกันทั้งข้อมูลและกฎ: ไม่มี UI,
disk, network หรือนาฬิกา (เวลา "ตอนนี้" เป็น argument เสมอ) feature ใช้ได้ (เหมือน `ore-core`). disk ของปฏิทินอยู่ใน
`ore-store` (V13, ดูเมลบน disk) ส่วนสิ่งที่ขอ service อยู่ใน `ore-sync` (ดูปฏิทินบน service)

- **ตัวตน** — `CalendarId` เป็นเลขที่ store ให้ (id ของ service อยู่ใน `Calendar.remote`); `EventId { calendar, event,
  instance }` ใช้ทั้งกับแถวและ occurrence: `event` คือ id ของ event เดี่ยวหรือของ series, `instance` คือที่ที่ series วาง
  instance นั้น (`InstanceStart`: วันสำหรับ all-day, instant สำหรับเวลา) — instance ที่ถูกแก้แยกจึงมี id เดิมเสมอ ไม่ว่า series
  สร้างมันหรือมันมีแถวของตัวเอง; `new_event_id` ทำ id (base32hex 26 ตัว) ให้ event ที่สร้างที่นี่ก่อน server ตอบ (create
  ส่งซ้ำได้โดยไม่เกิดสองอัน)
- **เวลา** — `EventTime::AllDay { start, end }` (วันปฏิทิน ไม่มี zone, `end` คือวันถัดจากวันสุดท้าย) หรือ `Timed { start,
  end, zone, end_zone }` (instant + ชื่อ zone IANA เป็น string, resolve ด้วย jiff); เวลาบนนาฬิกาที่ไม่มีจริง (ช่วงเลื่อน
  นาฬิกา) อ่านเป็นหลังช่วงนั้น, เวลาที่มีสองครั้งอ่านเป็นครั้งแรก; `Window` ยาวศูนย์ "เกิด" ที่ต้นของมัน
- **การซ้ำ** — `Rule` คือ RRULE หนึ่งบรรทัด (Daily–Yearly + BY* ทุกตัว + BYSETPOS + WKST; ซ้ำในวันถูกปฏิเสธ), `Rule::dates`
  ไล่วันที่ตาม RFC 5545 เอง (`skip_to` ข้ามช่วงเวลาที่ไม่ต้องอ่านของกฎที่ไม่จบด้วย COUNT); `Recurrence` เก็บบรรทัดตามที่
  เขียนมา (บรรทัดที่อ่านไม่ออกเก็บไว้ ส่งกลับไปเหมือนเดิม) และให้ `starts` ในหน้าต่างเวลา, `last_start`, `split` (this and
  following: series เดิมจบก่อน instance นั้น, series ใหม่เริ่มที่มันพร้อม COUNT ที่เหลือ), `replacing_rule`, `moving_first_day`
  (series ที่ย้ายวันแรก: กฎที่เอาวันจากวันแรก — weekly วันเดียว, monthly ตามวันที่หรือลำดับของวันในสัปดาห์ — ย้ายตาม
  ผ่าน `repeat::following` ทางเดียวกับ editor)
- **Occurrence** — `occurrences` ขยาย series ใน window (instance ที่ถูกแก้แทนของ series, ที่ถูกยกเลิกหายไป), เรียงแบบปฏิทิน
  (all-day ก่อน, เริ่มก่อน, ยาวกว่าก่อน, ชื่อ); `merging_copies` รวมสำเนาเดียวกันข้ามปฏิทิน (uid + instance) เลือกสำเนาของ
  organizer ก่อน (`also_on` บอกปฏิทินอื่นที่มีมัน)
- **ค้น** (`search`) — คำค้นเป็น `SearchQuery` เดียวกับเมล และตัดสินด้วย `Matcher::finds` ของ `ore-core` ผ่าน trait
  `Searchable` (`has(field, needle)`) — ความหมายของ "คำนี้อยู่ในนั้น" (`Folded` + `Reach`: ต้นคำ/ทั้งคำ, ไทยทุกที่ในคำ)
  จึงมีที่เดียวสำหรับทั้งเมลและปฏิทิน. field ไปที่ส่วนของ event: คำเปล่า = ชื่อ, ที่, รายละเอียด, organizer, แขก;
  `subject:` = ชื่อ, `from:` = organizer, `to:`/`cc:` = แขก (ชื่อ + email), `filename:` = ไฟล์แนบ; รายละเอียดที่เป็น HTML
  อ่านเป็นข้อความ (`plain`: tag หาย, inline tag ไม่เติมช่องว่าง, entity แปลงกลับ); วันที่ mailbox และ flag ไม่มีความหมาย
  กับ event จึงถูกข้าม และคำค้นที่ไม่มีคำที่ต้องการเลย (มีแต่ `-คำ` หรือ filter) ไม่เจออะไร
  - `Index` (`CalendarStore::search_index`: แถวของปฏิทินที่แสดง + zone + ลำดับปฏิทิน) สร้างครั้งเดียวต่อ revision ของ
    store; แต่ละส่วนของ event fold ครั้งแรกที่การค้นมองมัน (`OnceCell`) แล้วเก็บไว้ให้คำค้นถัด ๆ ไประหว่างพิมพ์
  - แต่ละ event อยู่ครั้งเดียว: event เดี่ยวและ instance ที่แก้แยกตามเวลาของมัน, series ตามครั้งถัดไปภายใน `REACH`
    (สองปี) ไม่อย่างนั้นครั้งสุดท้ายที่ผ่านมา — ข้าม instance ที่มีแถวของตัวเอง (`occurrence::first_in` รับ `own_row`)
    เพราะแถวนั้นถูก list เอง; event ที่ยกเลิกไม่อยู่; คำเชิญที่ผู้ใช้ปฏิเสธอยู่เฉพาะเมื่อ `search(…, declined)` บอก — Show
    declined events ปิดอยู่ หน้าไม่วาดมัน การค้นจึงไม่ list (ไม่งั้นกดผลแล้วหน้ากระโดดไปวันนั้นโดยไม่เห็นอะไร แต่เมนู Event
    และปุ่มยังทำกับ event ที่มองไม่เห็น); สำเนาข้ามปฏิทินรวมด้วย `merging_copies`
  - `Found { coming, past }`: กำลังมา (ยังไม่จบ) เร็วสุดก่อน; ที่ผ่านไปเก็บ `MOST` (100) อันล่าสุด แล้วเรียงวันล่าสุดก่อน
    ในวันเรียงตามเวลา (อ่านทีละวันได้เหมือนปฏิทิน)
  - `service_searches(query)` — สิ่งที่ถาม service ได้จากคำค้นเดียวกัน (สำหรับ event ก่อนที่ sync เก็บ): คำที่ต้องมี (ไม่ใช่ `-คำ`
    และ `filename:`) อยู่ในทุกการค้น, กลุ่ม OR แรกที่ทุกทางเลือกถามได้ให้หนึ่งการค้นต่อทางเลือก (service รู้แค่ "มีทุกคำ");
    ไม่มีคำที่ถามได้ = ไม่ถาม. คำตอบของ service กว้างกว่า (ไม่สน field) แต่ผลที่แสดงยังผ่าน `Matcher` ในเครื่องเสมอ
- **Layout** (กฎแบบ Google Calendar) — ตารางเวลาใช้นาทีบนนาฬิกาของวันนั้น สูงอย่างน้อย 15 นาที แบ่ง cluster และคอลัมน์
  แล้วขยายไปทางขวาเท่าที่ว่าง (`grid_minutes` ให้นาทีของเวลาหนึ่งบนวันหนึ่ง — ไม่มีเมื่อเป็นแถบหรือไม่อยู่บนวันนั้น);
  เป็นแถบเมื่อยาวตั้งแต่หนึ่งวันบนนาฬิกา (`is_spanning`): เที่ยงคืนถึงเที่ยงคืนของวัน 23 ชั่วโมงเป็นแถบ, 00:00–23:00 ของวัน
  25 ชั่วโมง (24 ชั่วโมงจริง) อยู่ในตาราง; แถบหลายวันใช้ lane (ยาวกว่าก่อน); แถวของเดือนวางแถบ + chip และวันที่ล้นแสดง rows−1 แถว + "N more" (`MonthRow::free_row`
  ให้แถวแรกที่ว่างทุกวันในช่วงหนึ่ง ไม่นับ event ที่กำลังย้าย); `grid` ให้สัปดาห์ตามวันเริ่มสัปดาห์ เดือนเป็นแถวละ 7 วัน และ
  เลขสัปดาห์ ISO จากวันกลางสัปดาห์
- **ย้ายด้วยมือ** (`moving`) — เวลาที่ผู้ใช้ให้ event ด้วยการลากหรือ ⌥ + ลูกศร อ่านบนนาฬิกาของ zone ที่ปฏิทินแสดงเสมอ (วางที่
  เส้น 10:00 ก็เริ่ม 10:00 แม้วันนั้นเลื่อนนาฬิกา; วันย้ายวันที่ นาทีย้ายนาฬิกา แยกกัน — ไปวันถัดไปแต่เร็วขึ้น 15 นาทีได้ทั้งสองอย่าง;
  เวลาที่นาฬิกาข้ามหรือแสดงซ้ำอ่านฝั่งที่ไม่สวนทางการย้าย: 15 นาทีก่อน 03:00 ในเช้าที่นาฬิกาเดินหน้าคือ 01:45 ไม่ใช่ 03:45):
  `moved(time, days, minutes, zone)` (ยาวเท่าเดิม, all-day ย้ายเป็นวัน),
  `lengthened` (ยืด/หดจากปลาย ไม่สั้นกว่า 15 นาทีและไม่เลยวันที่มันจบ), `drawn(day, from, to, zone)` (event ใหม่ที่ลากบน
  ชั่วโมงของวันหนึ่ง ลากขึ้นหรือลงก็ได้ อย่างน้อย 15 นาที), `quarter_start(day, minute, zone)` (ต้น 15 นาทีที่นาทีนั้นอยู่) —
  ทุกอันลงที่ 15 นาที (`QUARTER_HOUR`)
- **เวลาว่าง** — `FreeBusy::{Busy(times), Unknown}` + `free_slots` (ช่องที่ทุกคนว่างทีละ 15 นาทีในเวลาทำงาน; คนที่มองไม่เห็น
  ไม่ขวาง); `busy_times(occurrences, window, zone)` — เวลาไม่ว่างแบบที่ service บอกคนอื่น นับเฉพาะ event ที่ `takes_time`
  (ไม่ได้ตั้งว่าง ไม่ได้ปฏิเสธ ไม่ใช่ working location; คำเชิญที่ชนก็ใช้): ตัดให้อยู่ใน window ช่วงที่ทับกันรวมกัน เรียงตามเวลา.
  `BusyQuery { people, window }` (ถามด้วย address หรือ ID ของปฏิทิน) → `BusyTimes` (map ตาม id ที่ถาม);
  `FreeBusy::excluding(window)` เอาเวลาที่บันทึกของ event ที่กำลังย้ายออกจากเวลาของแขก (service รวมเวลาที่ทับกันแล้ว event อื่น
  ที่ทับช่วงนั้นจึงหายไปด้วย)
- **Reminder** — `due_reminders` ให้ popup ที่ถึงเวลาใน window (ของ event เองหรือค่า default ของปฏิทิน; all-day ไม่มี
  default) ข้ามปฏิทินที่ซ่อน, event ที่ยกเลิก, ที่ปฏิเสธ และที่ยังไม่ตอบเมื่อตั้ง `reminds_answered_only`
- **สิทธิ์** — `Permissions::of(event, calendar)` ตามกฎของ Google: แก้รายละเอียด, เชิญ/จัดการแขก, เปลี่ยนสิทธิ์แขก, ลบ, ตอบ,
  ตั้งค่าของตัวเอง, ย้ายปฏิทิน, เห็นรายละเอียด (kind พิเศษ, event ที่ล็อก, รายชื่อแขกไม่ครบ และสำเนาส่วนตัวจำกัดตามที่ควร)
- **การแก้** — `EventChanges` เก็บเฉพาะ field ที่เปลี่ยน (ส่งแบบ patch: field อื่นที่คนอื่นแก้ระหว่างนั้นอยู่ครบ), แขกเป็น
  `GuestChanges` (เพิ่ม/เอาออก/optional ตาม email ไม่สนตัวพิมพ์) ที่ทำกับรายชื่อล่าสุดของ server; `between` หาการแก้จากสอง
  สำเนา, `reverting` ให้การแก้ที่ undo ได้หลังส่งแล้ว (None เมื่อย้อนไม่ครบ: แขกที่เชิญใหม่เสียคำตอบ, call ที่เอาออก, series ที่
  เลิกซ้ำ); `CalendarListChange` (เลือก, สี, ชื่อ, ซ่อน, reminder default) — ตัวหลังแทนตัวก่อนชนิดเดียวกันได้
- **คำเชิญในเมล** — `ical` อ่าน/เขียน RFC 5545 (unfold, escape, fold ที่ 75 octet; บรรทัดพังใน component ถูกข้าม;
  BOM หน้าไฟล์ถูกข้าม; parameter หลายค่า `MEMBER="a","b"` อ่านได้ — ค่าต่อกันด้วย `,`; `text_of(bytes)` unfold เป็น octet ก่อน
  decode ตัวอักษรที่ fold ตัดกลางจึงกลับมาครบ แล้ว UTF-8 ไม่งั้น Latin-1) และ
  `defined_zone` แปลง VTIMEZONE ที่ระบบไม่รู้จัก (ชื่อ zone ของ Outlook) เป็น zone ของ jiff จริงผ่านกฎ POSIX (DST ทุกปี) หรือ
  offset คงที่; `Invitation::read` ได้ method, uid, instance, sequence, เวลา (DURATION นับวันบนนาฬิกาแล้วเวลาจริง, จำกัด
  3,660 วัน และ DTEND ที่ไกลกว่านั้นถูกข้ามแบบเดียวกัน; เวลาที่ไม่มี zone อ่านใน zone ของผู้ใช้), organizer, แขก และบรรทัดการซ้ำ; `Invitation::reply` เขียน iTIP REPLY
  สำหรับส่งคำตอบทางเมลให้ปฏิทินที่รับคำตอบแบบนั้น
  - `Invitation::standing(store, account, display)` → `Standing { event, clashes }` คือคำเชิญอยู่ตรงไหนบนปฏิทินของผู้ใช้.
    `event: OnCalendar::{Missing, Answerable { answer, target }, Held(id)}`: สำเนาหาด้วย UID **เฉพาะบนปฏิทิน primary** (ของ
    ผู้ใช้เอง: ปฏิทินของเพื่อนร่วมงานที่แชร์มาไม่ใช่ที่ตอบได้) และ**organizer ต้องตรงกัน** (`same_email`; สำเนาที่ไม่มี organizer
    คือของผู้ใช้เอง) — เมลจากใครก็ใส่ UID ของประชุมจริงได้ คำตอบจากการ์ดจึงไม่ไปถึง event ของคนอื่น; เลือกของ account ที่เมลมาถึง
    ก่อน แล้วที่ผู้ใช้เป็นแขก; instance หาผ่าน
    `occurrence` (instance ที่ series ไม่สร้างจริง = `Missing`); `target` คือทั้ง series เมื่อคำเชิญเป็นของ series
    (`is_series`); ตอบได้เมื่อ `Permissions::of(..).respond` ไม่งั้น `Held` (ผู้ใช้จัดเอง, ปฏิทินอ่านได้อย่างเดียว).
    `clashes` = event ของผู้ใช้เอง (`own_occurrences`) ที่มีเวลา ไม่ว่าง (`takes_time`) UID อื่น และทับเวลาจริง ๆ; คำเชิญทั้งวัน
    หรือที่ยกเลิกไม่มี
- **คำของ event** (`words`, `describe`) — `words::when` ("Tuesday 8 December · 09:00 – 09:15"), `range`, `days` และ
  `ANSWERS` (Yes / Maybe / No) ที่รายละเอียดของปฏิทินและการ์ดในเมลใช้ร่วม; `describe::repeats(event)` และ
  `describe::invitation_repeats(invitation)` บอกการซ้ำด้วยกฎเดียวกัน (zone ของ event เองก่อน); กฎรายปีที่มีวันแต่ไม่มีเดือน
  (`BYMONTHDAY=7` = ทุกวันที่ 7 ของทุกเดือน, `BYDAY=2MO` = จันทร์ที่สองของปี ตาม RFC 5545) ไม่ใช่วันเดียวต่อปี จึงเป็น "Custom"
- **Store** (`CalendarStore`) — ที่เดียวที่ UI อ่านปฏิทินและ event และที่เดียวที่เปลี่ยนมัน. เก็บ**สำเนาของ service แยกจาก
  คำขอที่กำลังไป**: สิ่งที่แสดง = สำเนาของ service + คำขอที่ยังไม่จบทำทับตามลำดับที่ทำ คำนวณใหม่ทีละ *family* (event เดี่ยว
  หรือ series กับ instance ที่แก้แยก ภายใต้ `EventId::whole`) ที่ถูกแตะ พร้อม family อื่นที่คำขอเดียวกันแตะ (ย้ายปฏิทิน:
  ต้นทาง + ปลายทาง; split: series + series ที่ต่อ). ผลคือไม่มีตัวนับ pending, recheck หรือ snapshot: sync เขียนสำเนาได้
  เสมอโดยการแก้ที่รออยู่ยังแสดงทับ; Undo ก่อนส่ง = ทิ้งคำขอ; service ปฏิเสธ = สำเนาของมันกลับมาแสดงเอง. การเปลี่ยนรายชื่อ
  ปฏิทินทำทับ `Calendar` แบบเดียวกัน
  - หน้า event จาก service (`apply_events`): สำเนาที่เก่ากว่า (`updated`) ไม่แทนที่ใหม่กว่า, สำเนาเดิม (etag + เนื้อหาเท่า)
    ไม่ลง journal; event เดี่ยวหรือ series ที่ยกเลิก = ลบทั้ง family, instance ที่ยกเลิกเก็บเป็น tombstone ตราบที่ series ยังอยู่
    และ tombstone ที่ไม่มี series ถูกเก็บกวาดตอนจบ listing; อ่านใหม่ทั้งหมด (`Listing::Rereading { since }`) ลบแถวที่ไม่ถูก
    list ซ้ำ ยกเว้นที่จบก่อน `since`: แต่ละครั้งที่ลอง (`begin_rereading`) จดแถวที่ list ใหม่ตั้งแต่ต้น และการอ่านใหม่ที่ค้าง
    ตอนปิด Ore ไม่มีอะไรจดไว้จึงไม่ลบอะไรจนกว่าครั้งใหม่จะจบ. แถวที่ service รับไประหว่างอ่าน (คำขอที่เสร็จ: `take_in` และ
    สำเนาในคำตอบ) ก็ถูกจด (`note_listed`) — หน้าที่ list ไปก่อนมันถูกสร้างหรือย้ายมาไม่มีมัน แต่มันอยู่ที่ service แล้ว. แถวที่ยกเลิกไม่แสดง (`event`, `occurrence`, `copies` ไม่ให้มัน)
  - `occurrence(id)` ของ instance ที่ยังไม่มีแถวของตัวเองให้เฉพาะเมื่อ series สร้างมันจริง (ตามกฎใน zone ของ series): id ที่ชี้
    เลยจุดจบของ series ที่ split แล้ว หรือวันที่ series ไม่ได้ลง เป็น `NotFound` ไม่ใช่ occurrence ที่ไม่มีอยู่
  - `to_read(account)` — ปฏิทินที่ full pass อ่าน ตามลำดับ: ที่แสดงก่อน แล้วที่ซ่อนแต่เคยอ่าน (ให้ทันกับที่มีอยู่แล้ว);
    ที่ซ่อนและไม่เคยอ่านไม่ถูกอ่าน จนกว่าผู้ใช้จะเลือกแสดงมัน
  - `journal` + `take_changes` ให้ disk thread เขียนเฉพาะสิ่งที่คำนวณใหม่ไม่ได้ (account, ปฏิทินที่ list + ระยะที่อ่าน, สำเนา
    ของ service, คำขอ); `load` คืน store และคำขอที่ถามค้างตอนปิดกลับเป็น due. สิ่งที่ store เก็บของ account (palette,
    settings, token ของ list) เปลี่ยนผ่าน `change_account` เท่านั้น: ทุก pass อ่านมันซ้ำ ค่าเดิมจึงไม่ลง journal และไม่ขยับ
    revision — ปฏิทินที่ sync อยู่ไม่ถูกวาดใหม่ หรือเขียนลง disk ทุก pass
- **คำขอ** (`request`) — `Work` ต่อ service (create, update, delete, respond, move, split, restore, เปลี่ยนรายชื่อปฏิทิน,
  เอาปฏิทินออกจากรายชื่อ — `Unsubscribe`)
  พร้อม `Stage` (state machine `Due → Asked → Due/Failed`): รอ `HOLD` 5 วินาทีก่อนถาม (Undo ทันได้), ติดต่อไม่ได้ = ถามใหม่
  นานขึ้นทุกครั้ง (15 วินาทีคูณสองถึง 1 ชั่วโมง, ไม่มีที่สิ้นสุด), trouble นับ (ครั้งที่ 8 = ปฏิเสธ), `reached` (อาจทำไปแล้ว
  → ค้นก่อนส่งซ้ำ) ไม่หายเมื่อ Try Again. คำขอที่แตะ `Key` เดียวกันไปทีละอัน (`claim` ให้เฉพาะหัวคิว; คำขอที่ล้มเหลวกั้นคิว
  ของมันจนกว่าจะ Try Again หรือ Discard). `Call` มีทุกอย่างที่ต้องใช้ถาม (id ของปฏิทินบน service, แถวที่คำขอจะทำให้เป็น).
  `answer`: ทำแล้ว = สำเนารับงานนั้น แล้วสำเนาที่ service ตอบกลับทับ; ไม่พบ = ลบเสร็จแล้ว (สำหรับ delete) หรือ "ถูกลบที่อื่น"
  (event หายพร้อมคำขอ); ปฏิเสธ = create/update/split เก็บไว้ (`Setback::NotSaved`, ยังแสดง) ส่วนอื่นทิ้ง (`Setback::Refused`);
  create ของ kind ที่ account ทำไม่ได้ จำ kind นั้นไว้ไม่เสนออีก (`Setback::UnsupportedKind`). คำตอบใหม่ของคำเชิญเดียวกัน
  และการเปลี่ยนค่าเดียวกันของปฏิทิน แทนอันก่อนที่ยังไม่ถูกถาม. `Unsubscribe` ทำทับแบบเดียวกัน: ระหว่างที่มันรอ ปฏิทินไม่อยู่ใน
  `calendars` และ event ของมันไม่ถูกอ่านออก (`event`, `occurrence`, `copies` และหน้าที่วาดกรองด้วยปฏิทินที่ list อยู่ —
  ไม่ต้องคำนวณ family ใหม่); ทำแล้วหรือไม่พบ = `remove_calendar` ทิ้งปฏิทินพร้อม event และคำขออื่นที่ไปถึงมัน; ปฏิเสธ =
  ปฏิทินกลับมา (`Setback::Refused`)
- **Intent** (`CalendarIntent` → `CalendarStore::apply`) — การแก้ในภาษาของผู้ใช้ กับ `Scope` ของ series: *This event*
  (instance ได้แถวของตัวเองทันที; การเปลี่ยนการซ้ำทำกับ instance ไม่ได้), *All events* (เวลาเลื่อนตามที่ occurrence เลื่อน
  บนนาฬิกาของ series และ series รายสัปดาห์วันเดียวย้ายวันตาม), *This and following* (split: series เดิมจบก่อน instance นั้น
  และ series ใหม่ — `following_series`: แขกถูกเชิญใหม่, call ใหม่ — ต่อจากที่นั่น; ที่ instance แรก = ทั้ง series; split ไม่ได้
  = `CantSplit` ไม่ขยายเป็นทั้ง series). ย้ายปฏิทินย้ายทั้ง series ภายใน account เดียว (+ การแก้ที่ปลายทางเป็นอีก step).
  ได้ `Change` (`Notice` ให้ app เขียนข้อความ, `account` ที่มันแตะ — การเปลี่ยนหนึ่งถึง account เดียวเสมอ — + step พร้อม
  reversal); `undo` ทิ้งคำขอที่ยังไม่ถูกถามทั้งชุด หรือถ้าส่งไปแล้วและทุก step มี reversal ก็ส่ง reversal (ไม่รอ hold) จาก step
  หลังสุด: create → delete, update → `reverting`, move → ย้ายกลับ, delete → restore (เฉพาะ event เดี่ยวของตัวเอง); การแก้ที่
  แจ้งแขกทางเมลแล้วไม่มี reversal (`UndoError::AlreadySaved` "That change has already been saved."); ปฏิทินที่หายไป (พร้อม
  account หรือออกจากรายชื่อ) ไม่ได้รับ reversal และการย้ายจากปฏิทินนั้นก็ไม่ย้ายกลับ (`Work::calendars`: move นับทั้งต้นทางและ
  ปลายทาง; `UndoError::NotFound`) — ไม่มีคำขอค้างถึงปฏิทินที่ไม่อยู่แล้ว และ event ไม่หายระหว่างทางกลับ. `RemoveCalendar` เอาปฏิทินของ
  คนอื่น (shared, public — `Calendar::is_removable`: ไม่ใช่ primary และ access ไม่ใช่ Owner) ออกจากรายชื่อของ account
  (`Notice::CalendarRemoved`; ของ account เองได้ `IntentError::OwnCalendar` "An account’s own calendars stay in its list.");
  Undo ได้ระหว่าง hold เท่านั้น — หลังจากนั้น service เอาออกไปแล้ว (`UndoError::AlreadySaved`). ปฏิทินที่อ่านได้อย่างเดียว
  ไม่รับการแก้ใดเลย (`IntentError::ReadOnly`) รวมถึงคำตอบคำเชิญ — ตอบผ่านสำเนาบนปฏิทินของตัวเอง ตรงกับ `Permissions::respond`
- **การซ้ำแบบของผู้ใช้** (`repeat::CustomRepeat`) — สิ่งที่ sheet Custom… สร้าง: ทุก `every` วัน/สัปดาห์/เดือน/ปี (1–99),
  วันในสัปดาห์ของรายสัปดาห์ (อย่างน้อยหนึ่งวัน: วันสุดท้าย toggle ออกไม่ได้), รายเดือนตามวันที่หรือวันในสัปดาห์ลำดับที่ของวัน
  แรก (`MonthlyOn`), และหยุดเมื่อไร (`Stop::{Never, OnDate, AfterTimes}`; วันสุดท้ายและจำนวนครั้ง 1–999 จำไว้ระหว่างสลับ).
  `of(rule, start, week_start, zone)` อ่านจากกฎของ series (ไม่มีกฎ = รายสัปดาห์วันของวันแรก, จบสามเดือนหลัง, 10 ครั้ง),
  วันเริ่มสัปดาห์ (`WKST`) เป็นของ series ตามเดิม ส่วนการซ้ำใหม่ใช้ `week_start` = Week starts on ของผู้ใช้
  (`Draft::custom_repeat(week_start, zone)` ที่ sheet ส่ง `browsing().weeks().first`) — ทุก 2 สัปดาห์ขึ้นไปที่มีหลายวัน
  นับสัปดาห์จากวันนี้ (อาทิตย์+จันทร์ เริ่มอาทิตย์ = 6, 7, 20, 21 ไม่ใช่ 6, 14, 20, 28 แบบที่ WKST=MO ให้), วันในสัปดาห์เรียงจาก
  วันเริ่มสัปดาห์ให้กฎที่มีอยู่เขียนกลับเหมือนเดิม; `rule(start, all_day,
  zone)` เขียนกฎสำหรับวันแรก — วันสุดท้ายก่อนวันแรกเป็นวันแรก; event ทั้งวันจบด้วยวันที่ มีเวลาจบด้วยวินาทีสุดท้ายของวันนั้น
  เป็น instant แบบที่ Google เขียน; `words(start)` คือคำที่ sheet แสดง ("Every 2 weeks on Monday and Wednesday, 6 times")
- **Draft** (`draft`) — event ระหว่างที่ผู้ใช้แก้ก่อนบันทึก กฎของ editor ทั้งหมดอยู่ที่นี่ไม่ใช่ใน view: `Draft::new_on(store, day,
  now, zone, random)` (event ใหม่บน `store.default_calendar()` — ปฏิทินหลักที่เขียนได้ ไม่งั้นอันแรกที่เขียนได้; ไม่มีก็ `None`
  — เริ่มที่ `new_event_start`: วันนี้ = ครึ่งชั่วโมงถัดไป วันอื่น = 09:00, ยาวตาม `default_event_minutes` ของ account),
  `Draft::new_from(store, start, zone, random)` (เหมือนกันแต่เริ่มที่ที่ให้: ดับเบิลคลิกบนชั่วโมงที่ว่าง),
  `Draft::of(&occurrence)` (event ที่มีอยู่ ณ เวลาของ occurrence นั้น), `Draft::duplicate(&occurrence, store, random)` (สำเนา
  บนปฏิทินเดิมเมื่อเพิ่มได้ ไม่งั้นบนปฏิทินที่ event ใหม่ไป: ผู้ใช้เป็นผู้จัด แขกถูกเชิญใหม่ call ใหม่ — `copy_of`). การแก้: ชื่อ ที่
  notes (notes ที่ไม่ได้แตะคง markup เดิม), สี, ปฏิทิน (`calendar_choices`: ใน account เดียวกันสำหรับ event ที่มีอยู่), ทั้งวัน
  (กลับเป็นมีเวลาได้เวลาเดิมคืน — บนนาฬิกาของมันเอง เลื่อนกี่วันตามวันของมันบนนาฬิกาผู้ใช้), เริ่ม (จบเลื่อนตามโดยยาวเท่าเดิม และการซ้ำรายสัปดาห์ย้ายวันตาม) / จบ (ก่อนเริ่มไม่ได้),
  การซ้ำ (`Repeating::{Never, Preset(Repeat), Custom(words)}`: แบบของ series เองคงไว้จนเลือกอื่น; `custom_repeat` /
  `set_custom_repeat` อ่านและเขียนแบบที่ผู้ใช้สร้างเอง — กฎเดิมได้ไม่เปลี่ยนอะไร วันที่ series เว้นไว้คงอยู่; เลื่อนวันแรกแล้ว
  การซ้ำที่เลือกใน editor ซึ่งเอาวันมาจากวันแรก — รายสัปดาห์วันเดียว, รายเดือนวันที่หรือวันในสัปดาห์ลำดับที่เท่านั้น — ย้ายตาม
  ไม่ว่าจะเป็น preset หรือแบบของผู้ใช้: `repeat::following`; วันสุดท้ายที่อยู่ก่อนวันแรกใหม่เลื่อนมาที่วันแรก:
  `repeat::ending_no_sooner_than`), ชนิด (`KindChoice`: event / out of office
  / focus time / working location — แต่ละชนิดตั้งสิ่งที่มันต้องการ), แขก (`read_guests` อ่านที่อยู่ที่พิมพ์คั่นด้วย , ; หรือขึ้น
  บรรทัด, `GuestError` บอกอันที่ไม่ใช่ที่อยู่; แขกคนแรกพาผู้ใช้เข้ารายชื่อเป็นผู้จัด; `lists` = อยู่ในรายชื่อแล้ว ทั้งแขกและผู้จัด
  — ไม่ถูกเชิญซ้ำ), การเตือน (ของปฏิทิน หรือของ event เอง),
  ว่าง/ไม่ว่าง, ใครเห็น, video call. `permissions(store)` / `read_only_reason` ตามสิทธิ์ของต้นฉบับ (คำเชิญแก้ชื่อไม่ได้ แต่สี
  และการเตือนเป็นของผู้ใช้). `has_changes` เทียบกับตอนเปิด, `can_save` = ใหม่ หรือมีการเปลี่ยน, `changes_a_series` (instance
  ของ series), `concerns_guests` (แขกจะได้ยินไหม); `save()` → `Save::Create(event)` / `Update { occurrence, changes }` /
  `Move { occurrence, to, changes }` ให้ผู้เรียกถามก่อนแล้วส่งเป็น intent
- **หาเวลาของ draft** (`draft/finding.rs`) — สิ่งที่ Find a Time ต้องรู้จาก event ที่กำลังแก้: `guests_to_ask()` (แขกที่ไม่ใช่
  ห้อง), `busy_query(day, zone)` (address ของพวกเขาตลอดวันนั้น), `saved_window` (เวลาที่บันทึกไว้, event ใหม่ไม่มี),
  `my_busy(store, window, zone)` — แถวของผู้ใช้เองจากปฏิทินในเครื่อง (`CalendarStore::own_occurrences`: ปฏิทินหลักของทุก
  account ไม่ว่าแสดงหรือซ่อน) ไม่นับ event ที่แก้อยู่และสำเนาของมัน (`is_edited`: id เดียวกัน หรือ UID เดียวกันที่ตำแหน่งเดียว
  กันใน series) — ไม่ต้องถาม service และ offline ก็เห็น; `length_to_find(store)` (ความยาวของ event, all-day ใช้
  `default_event_minutes` ของ account, อย่างน้อย 15 นาที), `hours_on(day, working, zone)` (เวลาทำงานที่ขยายให้คลุมส่วนของ
  event ในวันนั้น ถึง 0 หรือ 24 เมื่อข้ามเที่ยงคืน), `move_to(slot, zone)` (มีเวลา = คง zone เดิม, all-day = มีเวลาใน zone ของ
  ผู้ใช้; ผ่าน `set_time` ตัวเดียวกับ editor), `is_at(slot)`
- **คนที่แขกอาจเป็น** (`ore_core::people`, `MailStore::meet_correspondents`, `CalendarStore::meet_guests`,
  `ore_core::{typing_entry, choosing_entry, is_complete_address}`) — `People` จำคนตาม address (ไม่สนตัวพิมพ์, เขียนตามที่พบครั้งแรก): พบบน event
  กี่ครั้ง ผู้ใช้เขียนถึงกี่ครั้ง ในเมลกี่ครั้ง และชื่อที่ถูกเรียก (`Met::{OnEvent, WrittenTo, InMail}`; ชื่อหลายบรรทัดหรือเว้นวรรคหลายตัวเป็นชื่อเดียว, ชื่อที่เป็น
  address ไม่นับเป็นชื่อ, address ที่ส่งถึงไม่ได้ไม่นับ). `matching(typed, limit)`: ทุกคำที่พิมพ์ต้องเป็นต้นคำของชื่อหรือ
  address (`Needle` แบบ `Reach::Prefix` ของการค้น — ไม่สนเครื่องหมายเสียงและตัวพิมพ์, ภาษาไทยได้, domain เป็นคำหนึ่ง; ไม่มีคำ
  = ไม่มีใคร) เรียงคนที่พบบน event ก่อน แล้วคนที่ผู้ใช้เขียนถึงบ่อยกว่า (แบบ Gmail: newsletter ที่ส่งมาทุกวันไม่มาก่อนคนที่เคยเขียนถึง)
  แล้วที่พบในเมลบ่อยกว่า แล้วตาม address; ชื่อที่ให้คือชื่อที่ถูกเรียกบ่อยสุด (เท่ากัน =
  ชื่อที่ยาวกว่า แล้วตามตัวอักษร — ไม่ขึ้นกับลำดับที่พบ เพราะทั้งสอง store อ่านแบบไม่มีลำดับ). `meet_correspondents(people, newest)` = From/To/Cc ของเมล `newest` ฉบับล่าสุด (เมลของผู้ใช้เอง: To/Cc เป็น `WrittenTo`) (`select_nth_unstable` ไม่เรียง
  ทั้งหมด) ไม่นับเมลใน Junk และไม่เคยนับ Bcc; `meet_guests` = ผู้จัด (ยกเว้นผู้ใช้) และแขก (ยกเว้นผู้ใช้และห้อง) ของ event ที่
  ไม่ถูกยกเลิก. ข้อความในช่อง address (แขกของ event และ To/Cc/Bcc ของ composer ใช้ตัวเดียวกัน, `address/typing.rs`):
  `typing_entry` = ส่วนที่กำลังพิมพ์ (หลัง `,` `;` `>` หรือ address ที่ครบแล้ว, อย่างน้อย 2 ตัว;
  ไม่มีก็ `None`), `finished_entries` = แบ่งส่วนที่จบแล้ว (เป็นชิปของ composer ได้) กับส่วนที่กำลังพิมพ์,
  `choosing_entry(typed, person)` แทนส่วนนั้นด้วย `ชื่อ <address>` (ชื่อที่ต้อง quote ถูก quote — อ่านกลับด้วย
  `read_guests` ได้คนเดิม). app (`App::people_matching`) สร้าง `People` จากปฏิทินและเมล 2,000 ฉบับล่าสุดทุกครั้งที่ถาม แล้ว
  `forget` ทุก address ของผู้ใช้ (`senders()` ของทุก account ตอนนั้น) — งานในหน่วยความจำที่มีขอบเขต ทำทุกตัวอักษรได้
  ไม่ต้องหน่วง

## ปฏิทินบน service (`ore_calendar::sync`, `ore_sync::{calendar, google_calendar}`)

- **`CalendarSession`** — สิ่งที่ขอ service ของปฏิทินทุกชนิด (block, รันบน worker ของ account): `calendars(token)` = รายชื่อ
  ปฏิทิน (`CalendarList`: ทั้งหมดเมื่อไม่มี token, สิ่งที่เปลี่ยนเมื่อมี; token ที่หมดอายุ → อ่านทั้งหมดใหม่เป็น `complete`),
  `palette()` = สีของปฏิทินและ event, `settings()` = ค่าตั้งของ account, `events(calendar, read, page)` อ่าน event ทีละหน้าตาม
  `EventRead` (`Between(window)` = ช่วงที่จะแสดงก่อน, `Since(t)` = ทุกอย่างตั้งแต่ t จบด้วย token, `Changes(token)` = สิ่งที่
  เปลี่ยนหลัง token, `Past(window)` = ช่วงก่อน `HORIZON` ที่ผู้ใช้ไปดู, `Matching(words)` = event ที่มีทุกคำ ไม่ว่าเมื่อไร: สองอย่าง
  หลังไม่เปลี่ยน listing) ได้ `EventsRead::Page { events, removed, next }` (`Next::Page(token)` หรือ `End { token }`) หรือ `Expired`
  (token หมดอายุ: อ่านใหม่), และ `perform(call)` ทำ `Call` ของ store หนึ่งคำขอ → `Answer` หรือ `CallError` (`Gone` = ไม่มี
  แล้ว, `Trouble` = ลองใหม่ทีหลัง, `Server(ServerError)`), และ `subscribe(id)` ใส่ปฏิทินที่ service รู้จักด้วย ID นั้นลงรายชื่อ
  ของ account แสดงพร้อม event → ปฏิทินตามที่รายชื่อมีตอนนี้; ไม่มี หรือ account เห็นไม่ได้ = `Refused(NOT_FOUND)` คำเดียวกัน
  ทุก service ("There’s no calendar with that ID, or it isn’t shared with you."), อยู่ในรายชื่อแล้ว = แสดงอีกครั้ง; `busy(query)`
  ให้เวลาไม่ว่างของแต่ละคนใน window ตาม id ที่ถาม (คนที่ service ไม่ให้ account เห็น = `Unknown`; ผู้ใช้ไม่ได้อนุญาต =
  `Refused` ที่ไม่หยุดปฏิทิน)
- **State machine** (`ore_calendar::sync`) — หนึ่งตัวต่อ account แยกจากของเมล (`ore_core::sync`): service ของปฏิทินที่ล้มหยุด
  แค่ปฏิทิน. `State::{Resting { next, last }, Working(Pass), Paused { until, error, failures }, SignedOut}`, `Last::{Never,
  Synced { at, skipped }, Failed { at, why }}`; `step(&mut State, Event, now) -> Effect` (`List { hurry }`, `Perform`,
  `Read { calendar, page }`, `Changed`, `None`). ใช้กฎหยุดพักของเมลซ้ำ (`ServerError::pause_after`, `is_like`) และ `Status`
  ตัวเดียวกัน (sidebar แสดงแบบเดียวกัน)
  - **Full pass** — อ่านรายชื่อ (`Listed(to_read)`) แล้ว event ของแต่ละปฏิทิน หน้าละหนึ่ง job ตามลำดับ. ปฏิทินที่ยังไม่เคยอ่าน
    อ่านก่อนแค่ช่วงรอบวันนี้ (`GLIMPSE`: 6 สัปดาห์ก่อน 10 สัปดาห์หลัง, `Progress::Later` ต่อท้ายคิว) แล้วส่วนที่เหลือ
    (`Since(now − HORIZON)`, 365 วัน) หลังทุกปฏิทินในรอบได้ดูครั้งแรกแล้ว: account ใหม่เห็นทุกปฏิทินเร็ว; ปฏิทินที่อ่านแล้ว
    อ่านแค่สิ่งที่เปลี่ยน (`Changes(token)`). หน้าต่อไปถามด้วย read เดิม (`Page { read, token }`; token `None` = หน้าแรก)
    แม้เวลาผ่านไประหว่างหน้า
  - เริ่มเมื่อ — ครบ `FULL_PASS_EVERY` (5 นาที) หลังรอบก่อน, ผู้ใช้สั่ง (`Refresh`), ทางไป service อาจเปิดแล้ว (`Reconnect`),
    ผู้ใช้ดูปฏิทินขณะที่รอบก่อนเก่ากว่า `LOOKED_AFTER` (1 นาที, `Look`) และเมลนำคำเชิญที่ปฏิทินของ account ยังไม่มีมา
    (`Invited`: เหมือน `Refresh` แต่ account ที่หยุดพักรอให้ครบ และที่ signed out ไม่ถามอะไร); ระหว่างรอบ สิ่งเหล่านี้จดไว้ให้
    รอบสั้นตามมา
  - คำขอที่ถึงเวลา (`Due`) — ไปก่อน job ถัดไปของรอบ หรือเป็นรอบสั้นของตัวเองระหว่าง full pass (status คงที่รอบก่อนบอก)
  - ล้ม — ปฏิทินที่อ่านไม่ได้ (refused, garbled …) ถูกข้าม (`Last::Synced { skipped }` + `unread()` บอกเหตุผล) ให้ที่เหลือ
    ไปต่อ; สิ่งที่หยุดทุกอย่าง (ติดต่อไม่ได้, ขอถี่ไป, sign in ถูกปฏิเสธ) หยุดพักนานขึ้นทุกครั้งที่ซ้ำ; ไม่มี credential =
    `SignedOut` จนกว่าจะ `Refresh`
  - ย้อนไปก่อน `HORIZON` (`LookBack(stretches)`) — sync เก็บแค่หนึ่งปีย้อนหลัง; หน้าที่ไปไกลกว่านั้นให้ปฏิทินที่แสดงอ่านช่วงนั้น
    (`Past(window)`) เป็นรอบเงียบของตัวเองระหว่าง full pass (status คงที่รอบก่อนบอก) หรือต่อท้าย job ของรอบที่ทำอยู่; หยุดพัก
    หรือ signed out = ไม่อ่าน. ช่วงที่อ่านไม่ได้ไม่ทำให้ปฏิทินเป็น "อ่านไม่ได้" (`skipped`): ปฏิทินยังตรงกับ service อยู่ และช่วงนั้น
    ถูกขออีกเมื่อผู้ใช้กลับไปดู. `State::looking_back()` บอกช่วงที่กำลังอ่านหรือรออยู่ในรอบ (ไม่มีสถานะเก็บซ้ำ)
  - ค้นบน service (`Search(reads)`) — คู่ (ปฏิทิน, คำ) แต่ละคู่เป็น `Matching` read ข้าง ๆ แบบเดียวกับ `Past`: รอบเงียบของตัวเอง
    ระหว่าง full pass หรือต่อท้าย job ของรอบที่ทำอยู่ โดยแทน search read ที่ยังไม่เริ่ม (คำใหม่แทนคำเก่า; read ที่ทำอยู่ทำจนจบ);
    หยุดพักหรือ signed out = ไม่ค้น; ล้มก็ไม่ทำให้ปฏิทินเป็น "อ่านไม่ได้". `State::searching()` บอก read ที่กำลังค้นหรือรออยู่
  - เพิ่มปฏิทิน (`Subscribe(id)`) — job `Subscribe` ต่อจาก job ที่ทำอยู่ (ก่อนที่เหลือของรอบ ต่อจากปฏิทินอื่นที่กำลังเพิ่ม)
    หรือรอบของตัวเองระหว่าง full pass; หยุดพักอยู่ = ลองใหม่ทันทีโดยเพิ่มก่อน; signed out = ไม่ขอ. service ใส่ลงรายชื่อแล้ว
    (`Subscribed(Some(calendar))`) → อ่านปฏิทินนั้นต่อทันที (ช่วงรอบวันนี้ก่อน); ปฏิเสธไม่ทำให้รอบล้ม (ผู้ใช้รู้เหตุผลใน sheet).
    สิ่งที่ผู้ใช้ขอ (เพิ่ม, read ข้าง ๆ) ที่รอบไม่ได้ทำเพราะจบก่อน ไปต่อหลังรอบนั้น: ใน full pass ถัดไปหรือรอบของตัวเอง.
    `State::subscribing()` บอก ID ที่กำลังเพิ่มหรือรออยู่, `stopped_for()` บอกเหตุที่ account ไม่ขออะไร (หยุดพัก, signed out)
  - หาเวลาว่าง (`FindBusy(query)`) — job `Busy` ต่อจาก job ที่ทำอยู่ แทนคำถามก่อนหน้าที่ยังไม่ได้ถาม (ผู้ใช้ไปวันอื่นแล้ว) หรือรอบ
    ของตัวเองระหว่าง full pass; หยุดพักหรือ signed out = ไม่ถาม. ตอบ (`FoundBusy`) หรือล้มก็ไม่ทำให้รอบล้ม (ผู้ใช้เห็นเหตุผลใน
    sheet). `State::finding_busy()` บอกคำถามที่กำลังถามหรือรออยู่
  - `Adding` — ตามการเพิ่มหนึ่งครั้ง (ID, `Stage::{Asking, Ended(result)}`): `answered(result)` เมื่อ service ตอบ,
    `settle(state)` จบด้วย `stopped_for()` เมื่อ account หยุดโดยไม่มี job ของมันเหลือ
  - `Finding` (`sync/finding.rs`) — ตามคำถามหนึ่งครั้ง (`BusyQuery`, `Stage::{Asking, Ended(result)}`): `answered(result)`
    เมื่อ service ตอบ, `settle(state)` จบด้วย `stopped_for()` เมื่อ account หยุดโดยไม่มี job ของมันเหลือ. `EventRead` / `Page`
    แยกไปอยู่ใน `sync/read.rs`
  - `Search` — ตามการค้นหนึ่งครั้ง (คำของมัน, `Stage::{Reading { missed }, Ended(result)}`): `failed(read, why)` จดเหตุผล
    แรกที่ read ของมันเองล้ม, `settle(state)` จบเมื่อ `searching()` ไม่มี read ของมันเหลือ — ล้มด้วยเหตุผลที่จดไว้, ด้วย error
    ของการหยุดพัก หรือ `NoCredentials` เมื่อ account หยุด ไม่อย่างนั้นสำเร็จ; `searched()` → `Searched::{Searching, Done,
    Failed(error)}`
  - `Past` — เดือน (UTC) ก่อน horizon ที่แต่ละปฏิทินอ่านแล้วตั้งแต่ Ore เปิด: `wanted(calendars, window, now, reading)` ให้แต่ละ
    ช่วงเดือนติดกันที่ยังไม่อ่านและไม่ได้กำลังอ่าน เป็นหนึ่ง stretch ที่จบไม่เกิน horizon — เดินทีละวันในเดือนเก่าอ่านเดือนนั้นครั้งเดียว,
    หน้าปีอ่านเฉพาะเดือนที่ยังไม่อ่าน; `read(calendar, stretch)` จดเมื่อ stretch อ่านจบหน้าสุดท้าย
- **`Job` + `run`** (`ore_sync::calendar::job`) — งานหนึ่งชิ้นบน worker ของ account: `List { token, extras }` (รายชื่อ + สีและ
  ค่าตั้งเมื่อ `extras`; service ที่ไม่ให้สีหรือค่าตั้งแต่ยังตอบอยู่ = คงของเดิม ไม่ทำให้รายชื่อล้ม), `Perform(calls)` (ทีละคำขอ:
  `Gone`/`Trouble`/`Refused` เป็น `Outcome` ของคำขอนั้น, สิ่งที่หยุดทุกอย่างหยุด job และคำขอนั้นกับที่เหลือเป็น `Unreachable`),
  `Read { calendar, read, page }`, `Subscribe { remote }` → `Done` (`Subscribed { remote, result }`), `Busy { query }` → `Done::Busy
  { query, result }`; `Job::failed(error)` =
  ผลเมื่อไม่มี worker ทำได้
- **`Syncing`** (`ore_sync::calendar::syncing`) — ระหว่าง state machine กับ `CalendarStore` เหมือน `Syncing` ของเมล: `wake(now)`
  (คำขอถึงเวลา, full pass ถึงเวลา, หยุดพักจบ), `handle(event)` ทำสิ่งที่ step ขอกับ store (`hurry` คำขอที่รอ, token ของรายชื่อ,
  `claim`, read ของ listing — ครั้งแรกของการอ่านทั้งหมด ทั้งหลังมองสัปดาห์รอบวันนี้ (`Glimpsed` → `Rereading` จาก `HORIZON`:
  event ที่ถูกลบระหว่างนั้นไม่มี token ไหนบอก) และหลัง token หมด เรียก `begin_rereading`) แล้วคืน `Job`, `finished(done)` เอาผลลง
  store (`apply_calendar_list` + สี + ค่าตั้ง, `apply_events` + listing ถัดไป, `answer` → `Setback` ใน `Turn` ให้ app เขียน
  notice) แล้วคืน job ถัดไป; token หมดอายุ (`Expired`) = อ่านใหม่ทั้งหมดจาก `HORIZON`; `next_wake` บอกเวลาที่ต้องปลุก.
  สีและค่าตั้งอ่านกับรายชื่อในรอบแรกแล้วทุก `EXTRAS_EVERY` (1 ชั่วโมง). `look_back(store, window, now)` = ผู้ใช้ไปที่
  `window`: ปฏิทินของ account ที่แสดง (`to_read` ∩ `is_shown`) ได้ `LookBack` ของสิ่งที่ `Past::wanted` ให้ (ลบที่
  `looking_back` อ่านอยู่); `Past` ของ `Syncing` จดเมื่อ `Past` read จบ. `search(store, words, now)` = ทุกปฏิทินที่แสดง ×
  ทุกคำ เป็น `Search` ใหม่ (แทนอันก่อน), `searched(words)` บอกผลเมื่อคำตรงกัน; event ที่เจอลง store ด้วย `apply_events` แบบ
  read อื่น ๆ (ไม่เปลี่ยน listing) การค้นในเครื่องจึงเจอมันทันที. `add(store, id, now)` = ผู้ใช้ขอปฏิทินนั้น (`Adding` ใหม่ +
  `Subscribe`); ปฏิทินที่ service ให้ลง store ด้วย `CalendarStore::take_added` (จับคู่กับแถวในรายชื่อแบบ `apply_calendar_list`
  และทิ้งคำขอเอาออกจากรายชื่อที่ยังรออยู่ของมัน: ผู้ใช้อยากได้มันแล้ว และ service มีมันแล้ว); `take_added()` ให้การเพิ่มที่จบ
  (ID, `Ok(calendar)` หรือเหตุผล). `find_busy(store, query, now)` = ผู้ใช้ถามเวลาว่าง (`Finding` ใหม่แทนอันก่อน + `FindBusy`),
  `take_busy()` ให้คำตอบเมื่อจบ ครั้งเดียว; `give_up(why)` จบทุกอย่างที่ยังรออยู่ (การเพิ่มและคำถาม) เมื่อ line ของ account หยุด
- **`demo::DemoCalendar`** — service ของปฏิทินใน memory ของ account demo และของ test (`DemoCalendarSession` เป็น
  `CalendarSession` ตัวจริง: ทุกอย่างเหนือ session ทำงานเหมือนกับ Google). การเปลี่ยนทุกครั้งได้ version ถัดไป token = version
  (`Changes` ให้ event ที่เปลี่ยนตามที่เป็นตอนนี้ + id ที่ถูกลบ; token ก่อน `expire_tokens` หรือที่ไม่เคยให้ = `Expired`); อ่าน
  หน้าเดียวจบ, รายชื่อให้ทั้งหมดทุกครั้ง. คำขอ: ตรวจว่าสิ่งที่คำขอชี้ยังอยู่ (ไม่อยู่ = `Gone` เหมือน Google; create ที่มีแล้ว =
  สำเนาเดิม) แล้ว**เก็บแถวที่ store คำนวณมากับ call** (`Call::rows`) เป็นของมันพร้อม version, etag และ `updated` จาก clock
  ที่ให้มา: กฎของการแก้มีที่เดียวคือ store. event เดี่ยวหรือ series ที่ลบถูกเก็บไว้ข้าง ๆ พร้อม instance ของมัน (restore ได้),
  instance ที่ยกเลิกอยู่เป็นแถวยกเลิกตราบที่ series ยังอยู่, ย้าย = ลบจากต้นทาง + แถวที่ปลายทาง, call ที่ขอ (Pending) = Google
  Meet ทันที (call เดิมทุกครั้งต่อ request id). `Matching` ให้ event ที่ไม่ยกเลิกซึ่งมีทุกคำ (fold แบบเดียวกับ `ore-core`) ในชื่อ ที่
  รายละเอียด organizer หรือแขก. `with_shared(calendars)` = ปฏิทินที่ account เพิ่มลงรายชื่อได้ด้วย ID (ไม่สนตัวพิมพ์): ที่แชร์ให้
  และที่ account เอาออกไป (เพิ่มกลับได้, event ยังอยู่). `busy(query)` อ่านจาก event ของปฏิทินของคนนั้นเมื่ออยู่ในรายชื่อหรือ
  แชร์ให้ (`busy_times`, วันอ่านใน zone ของปฏิทิน) ไม่งั้น `Unknown`. `put` / `delete` / `list` = การเปลี่ยนจากเครื่องอื่น, `fail_with`
- **`google_calendar::GoogleCalendarSession`** — Google Calendar API v3 ผ่าน `google::Google` ชุดเดียวกับ Gmail (token เดียว,
  ข้อความเป็นคำของ "Google Calendar", quota 600 request ต่อนาทีต่อ account ทุก request เท่ากัน); 404/410 = `Gone`, 409/412 = `Conflict` (`api::Reply`) ให้ผู้เรียกตีความ
  - scope (`google::SCOPES`, ขอพร้อมของ Gmail ตอน sign in) — `calendar.events` (event ทุกปฏิทิน: อ่าน แก้ ย้าย ตอบ),
    `calendar.calendarlist` (รายชื่อ สี การซ่อน การแจ้งเตือนของปฏิทิน), `calendar.settings.readonly` (ความยาว event ตั้งต้น
    ฯลฯ), `calendar.events.freebusy` (เวลาไม่ว่างของคนที่เชิญ บนปฏิทินที่ account เห็นได้) — แคบกว่า `calendar` ที่แชร์และลบ
    ปฏิทินได้. account ที่ sign in ก่อนมี scope เหล่านี้ (หรือผู้ใช้ไม่ติ๊ก) ได้ 403 ที่ไม่
    อนุญาต: รายชื่อหรือ event → `SignInRefused` ("Google didn’t let Ore see and change this account’s calendars: sign in
    again, and allow it.") ปฏิทินของ account นั้นหยุดรอ sign in ขณะเมลทำงานต่อ (`calendar::Syncing` แยกจากของเมล);
    settings แค่เสริม → `Refused` ที่ไม่หยุดอะไร (`unless_refused`: ปฏิทินใช้ค่าเดิม). sign in ใหม่ → access token ที่ถืออยู่
    ถูกปล่อยเมื่อถูกปฏิเสธครั้งถัดไปและขออีกครั้งทันที (ด้านบน) + app `refresh_calendars(account)`
  - อ่าน — รายชื่อจาก `calendarList` (250 ต่อหน้า, `showDeleted` + `showHidden`: ที่ถูกลบหรือออกจากรายชื่อเป็น `removed`);
    event ด้วย `singleEvents=false` (series มาเป็น series, instance วางที่นี่) ทีละ 500 ตาม `timeMin`/`timeMax` หรือ `syncToken`;
    `Matching(words)` ส่ง `q=words` (Google ค้นชื่อ ที่ รายละเอียด และคน) ไม่จำกัดเวลา;
    `Between`/`Past`/`Matching` จบโดยไม่มี token, `Since`/`Changes` ต้องจบด้วย token (ไม่มี = `Garbled`); `api::Events` แยก 410 ของ `Changes`
    (token หมดอายุ = `Expired`) จาก 404 (ปฏิทินหายจาก Google = `Refused`): ปฏิทินที่หายถูกข้ามพร้อมเหตุผล ไม่ถูกอ่านใหม่
    ทั้งหมด
  - แปล (`mapping`) — event เดี่ยวหรือ series ที่ยกเลิก = `Removed(id)`, instance ที่ยกเลิก = แถวที่ยกเลิก เวลาจาก
    `originalStartTime`; id, เวลา หรือ `updated` ที่ขาดหรืออ่านไม่ได้ = `Garbled` (ไม่ลบหรือข้ามเงียบ ๆ; store ใช้ `updated`
    เรียงสำเนา) ส่วนค่า enum ที่ไม่รู้จักเป็นค่าปกติ (kind, การมองเห็น, คำตอบ …); reminder แบบ sms ไม่นับ, ไฟล์แนบต้องมี
    `fileUrl`
  - เขียน (`body`) — event ใหม่เป็น body เต็มพร้อม id ของ Ore และขอ Google Meet (`createRequest`) เมื่อ call ยัง Pending;
    การแก้เป็น patch เฉพาะ field ที่เปลี่ยน (`null` = เอาออก: เวลาเขียน `date`/`dateTime` พร้อม null ของอีกแบบ, สีกลับเป็นของ
    ปฏิทิน = `colorId: null`, instance ไม่ส่งการซ้ำ); kind พิเศษเขียน property ของมัน (working location บังคับ public +
    transparent)
  - ทำคำขอ (`performing`) — ทุกการเขียนส่ง `sendUpdates=all|none` ตาม `notify`, `conferenceDataVersion=1` และ
    `supportsAttachments=true`:
    - create — เมื่อ `reached` อ่าน id ของ Ore ก่อน; 409 (id ถูกใช้โดยครั้งที่คำตอบหาย) → อ่าน event นั้น; ที่ถูกลบที่อื่นแล้ว
      = `Gone`
    - update — patch ตรง ๆ; การแก้แขกอ่านฉบับล่าสุด → `GuestChanges::applied_to` รายชื่อนั้น → patch พร้อม `If-Match: etag`,
      412 → ทำใหม่บนฉบับใหม่ (ไม่เกิน 3 ครั้ง แล้ว `Trouble`); รายชื่อไม่ครบ (`attendeesOmitted`) = `Refused`
    - instance ที่ยังไม่มี id ที่นี่หาจาก `instances?originalStart=…&showDeleted=true` (ไม่เดา id)
    - respond — patch `attendeesOmitted: true` กับแขกที่เป็นปฏิทินนี้คนเดียว: คำตอบของคนอื่นไม่ถูกเขียนทับ
    - move — `move?destination=`; เมื่อ `reached` ค้นที่ปลายทางก่อน; คำตอบ = สำเนาที่ปลายทาง + แถวต้นทางเป็น `removed`
    - split — patch การซ้ำของ series ตามแถวของ call, ลบ instance ที่แก้แยกตั้งแต่จุด split (เป็น `removed`), สร้าง series ที่ต่อ
    - restore = patch `status: confirmed`; delete: 410 = `Gone`; เปลี่ยนรายชื่อ = patch `calendarList` (`colorRgbFormat=true`)
  - เพิ่มปฏิทิน (`subscribe`) — `POST users/me/calendarList` ด้วย `{ id, selected: true, hidden: false }` (Google เพิ่มแบบไม่แสดง
    event ถ้าไม่บอก); 409 = อยู่ในรายชื่อแล้ว (อาจซ่อนอยู่) → patch ให้แสดงอีกครั้ง; 404 = `Refused(NOT_FOUND)`. อยู่ใน scope
    `calendar.calendarlist` ที่ขออยู่แล้ว
  - เวลาว่าง (`busy`) — `POST freeBusy` ด้วย `timeMin`/`timeMax` + `items` ทีละ 50 คน (`BUSY_PER_QUERY`, ที่ Google ตอบได้ต่อ
    ครั้ง); `mapping::busy` อ่านคำตอบตาม id ที่ถาม (ไม่สนตัวพิมพ์): มี `errors` หรือไม่มีในคำตอบ = `Unknown`, เวลาที่อ่านไม่ได้ =
    `Garbled`. 403 ที่ไม่อนุญาต (sign in ก่อนมี scope) = `Refused("Google didn’t let Ore see when people are busy: sign in
    again, and allow it.")`: หยุดแค่คำถามนี้ ปฏิทินทำงานต่อ
  - `testing::GoogleCalendar` (test เท่านั้น) — Google Calendar ใน memory หลัง `Http`: รายชื่อ, event ต่อปฏิทิน, เลขการ
    เปลี่ยนเป็น sync token (`forget_tokens`), instance ที่ series สร้าง (`<series>_<start>`), patch แบบ merge + etag, move,
    `page_by`, `fail_next(method, …)`, `lose_next_answer`

## ปฏิทินในหน้าต่าง (`ore-feature-calendar`)

- **ที่ของมัน** — pane `Shows::Calendar`: switch Mail | Calendar บนแถบบน หรือ ⌃⌘2 ไปหามัน เปิดเป็นแท็บของตัวเองเมื่อยังไม่มี และ Add Pane ›
  Calendar วางมันข้างเมล. แถบของปฏิทินอยู่บนสุดของ pane; Refresh Calendars อยู่ที่ของ Get Mail บนแถบบนสุด. `App::follow_calendar_pane`:
  พอแสดง อ่าน zone และนาฬิกาใหม่แล้วถาม service; พอไม่แสดง ปล่อยสิ่งที่เลือกไว้
- **หน้าและการเดิน** — `Page` คือวันที่ view หนึ่งวาด (Day, Week ตาม `Weeks`, Month = สัปดาห์เต็มของเดือน, Year, Schedule = 28 วัน
  จากวันที่ไป ก้าวทีละ 28 วันจึงต่อกันพอดีไม่ว่าเดือนยาวเท่าไร; view `"days"` ที่ Ore รุ่นก่อนเก็บไว้อ่านเป็นไม่มี จึงเปิดเป็น Week);
  `Browsing` ถือ view, วันที่ไป, `Picked` (`Nothing` /
  `Event(id)` เลือกไว้ / `Details(id)` เลือกไว้และรายละเอียดเปิด — enum เดียวแทน id + bool) และ `Aside` (วันที่ list ข้างหน้า)
  — เปลี่ยนหน้าแล้ว aside ปิด; `pick(Some/None)`, `open(id)`, `close_details()` (event ยังเลือกอยู่), `reveal(id, day)`
  (ไปวันนั้นแล้วเปิดรายละเอียด), `go_to(day)` (event ที่เลือกอยู่ต่อเมื่อหน้าใหม่วางวันชุดเดิมเท่านั้น: วันของเดือนถัดไปบนหน้า
  เดือนนี้พาไปหน้าของเดือนนั้น ที่อาจไม่วาด event ที่เลือก)
- **จัด event ครั้งเดียวต่อ frame** — `Drawn::new` แยก event ของหน้าเป็นแถบหลายวัน (`spanning`: ทั้งวัน หรือยาวตั้งแต่หนึ่งวัน),
  event มีเวลาของแต่ละวัน (`timed`: ข้ามเที่ยงคืนอยู่ทั้งสองวัน) และที่ทำงานของแต่ละวัน (`places`: Day/Week เขียนใต้วันที่
  ไม่วาดเป็น event); `of_day` คือ event ของวันหนึ่งตามลำดับที่ list: ทั้งวันก่อน แล้วตามเวลาเริ่ม ยาวก่อนสั้น;
  `step_from` เดินลำดับเดียวกันวันต่อวันให้คีย์บอร์ด (แต่ละ event ครั้งเดียว, กรองด้วยสิ่งที่หน้าวาดจริง)
- **Day/Week/Days** (`time_grid`, view ที่ `Kind::has_hours`) — คอลัมน์ต่อวัน, แถบทั้งวันด้านบน, ไม้บรรทัด 24 ชั่วโมงที่เลื่อนได้ (เปิดที่ที่ผู้ใช้เลื่อนทิ้งไว้, ไม่งั้น
  ก่อนตอนนี้หนึ่งชั่วโมงในวันนี้ หรือต้นชั่วโมงทำงาน; เมื่อเปิดมาพร้อมรายละเอียดของ event ที่มันวาดในชั่วโมง — การแจ้งเตือนหรือผลค้น
  — จัด block นั้นไว้กลาง (`scroll_center_in_instant`) แทน) วาง event ซ้อนกันตาม layout ของ `ore-calendar` และเส้นเวลาตอนนี้; event ที่สั้นสูงพอสำหรับหนึ่งบรรทัดเต็มเสมอ
  ไม่ว่าชั่วโมงสูงเท่าไร (`hours::least_minutes`, จึงนับการซ้อนตามที่วาดจริง) และคำในมันมีแต่บรรทัดที่เต็ม: ชื่อก่อน แล้วเวลา แล้วที่ เท่าที่พอ
- **Month** (`month`) — สัปดาห์เต็มของเดือนแบ่งความสูงเท่ากัน ความสูงของสัปดาห์แรก (`Seen::week_height`) บอกว่ามีที่กี่แถว
  (`place_month_row`): event หลายวันเป็นแถบข้ามวัน วันเดียวเป็นเส้นในวัน แถวสุดท้ายของวันที่ล้นเป็น "N more"; กดวันหรือ
  "N more" list วันนั้นข้างเดือน กดสองทีเปิดวันใน Day
- **Year** (`year`) — 12 เดือนเต็มหน้าแบบปฏิทินแขวน เรียบ ๆ ไม่มีอะไรบนวันนอกจากเลข (เว้นแต่เปิด Shade busy days ใน
  Settings › Calendar, `busy_year`, `calendar.busy-year`: วันของเดือนเองบนวง `bg_accent` (หมึก หรือ accent ที่ผู้ใช้เลือก) จางสี่ระดับตามจำนวน event —
  `busyness::Heat`: 1, 2, 3–4, 5+ — แบบ year view ของ Apple Calendar; ผู้อ่านหน้าจอได้ยิน "N events"): แต่ละเดือนคือชื่อ (ตัวใหญ่ 20 pt
  ตรงกับขอบวงของวันในคอลัมน์แรก; เดือนนี้เป็น signal) อักษรย่อของวัน แล้วหกสัปดาห์เสมอ (`grid::six_weeks`) เดือนในแถวเดียวกัน
  จึงสูงเท่ากัน — วันทำงานหมึกตัวหนา (`ui_medium`), เสาร์–อาทิตย์ `text_muted`, วันของเดือนก่อน/หลัง `text_faint` อย่างที่ Month ทำ
  และไม่ใช่ปุ่ม (key `year-{day}` จึงมีที่เดียว), วันนี้ในวง signal ตัวขาว, วันที่ list ข้างหน้าบนพื้น
  `pressed` (พื้นของแถวที่เลือกของ kit), hover เป็นวง `hover`; ชื่อเดือนกว้างเท่าตัวมัน (hover จึงพอดีชื่อ) และถูกตัดแทนล้นไปเดือนข้าง ๆ.
  จำนวนเดือนต่อแถว (4, 6, 3, 2 หรือ 1) เลือกจากขนาดหน้า (`Seen::year_size`) ให้เลขของวันใหญ่ที่สุดที่ยังมีที่
  (`YearLayout::fitting`: ตัวเลขสองหลักกับช่องถึงวันถัดไปทางขวาง บรรทัดหนึ่งทางตั้ง — มี aside ก็เหลือสามต่อแถว, หน้าต่างเล็กสุดกับ
  aside เหลือหนึ่ง); เลขเท่า `ui` ตราบที่มีที่ เล็กลงตามวันในหน้าเล็กแต่ไม่ต่ำกว่า 10 pt, วงไม่เกิน `DAY_NUMBER`. เดือนเต็มหน้า
  ตราบที่พอ หน้าที่เตี้ยเกินเลื่อนขึ้นลงแทนบีบสัปดาห์ให้เตี้ยกว่าบรรทัดของเลขเล็กสุด (`SMALLEST_WEEK`) — ความสูงจึงไม่ทำให้เดือน
  ต่อแถวมากจนตัวเลขชนกันทางขวาง; กดวัน list วันนั้น กดสองทีเปิด Day กดชื่อเดือนเปิด Month
- **Schedule** (`schedule`) — วันของหน้าที่มี event เรียงกัน หัววันบน `surface::tile` ค้างบนสุด (`sticky_top`) จนหัววันถัดไปดันออก (หัวข้อของผลค้นเหมือนกัน); event หลายวัน
  อยู่ใต้ทุกวันของมัน เวลาบอกว่าเริ่มหรือจบในวันนั้น ("From 23:00" / "Until 01:00"); หน้าไม่มี event บอก "Nothing Scheduled";
  scroller มี key ตามวันแรกของหน้า หน้าใหม่จึงเริ่มบนสุด; แถวกว้างไม่เกิน `MEASURE` เวลา ชื่อ และคำตอบจึงไม่ห่างกันบนจอกว้าง
- **list ข้างหน้า** (`aside`) — event ของวันหนึ่งเต็ม ๆ ข้าง Month/Year (panel ไม่ใช่ popover จึงไม่บังวันที่ดูอยู่): หัวเปิดวันใน
  Day, กด event เปิดวันนั้นใน Day พร้อมรายละเอียดของมัน (`Browsing::reveal`), ปุ่ม × ปิด
- **แถว event** (`listing::event`) — ที่เดียวที่ Schedule กับ aside ใช้: เวลาในวันนั้น (`when::on_day`), จุดสี (วงเมื่อยังไม่ตอบ),
  ชื่อ, ที่, เครื่องหมาย video call, คำตอบ
- **event ที่ถอยไป** (`Look::steps_back`: จบแล้ว หรือปฏิเสธ; ไม่ใช่อันที่เลือก และไม่ใช่เมื่อระบบขอ contrast เพิ่ม) — จางแค่สีของมัน (พื้น ขอบ จุด
  เหลือ `FADED`) คำไม่จาง: ชื่อเป็น `text_muted` เท่ากับเวลาและที่; ที่ปฏิเสธเหลือแต่เส้นขอบเปล่า ๆ. ห้ามใช้ `opacity` กับสิ่งที่มีคำอยู่ข้างใน.
  `look/tests.rs` ยึดว่าคำทุกคำบน event ได้ ≥ 4.5:1 กับสีทุกสีที่ Google ให้ปฏิทินและ event ทุกคำตอบ ทั้งสอง appearance
- **header** (`header::navigation`, key `calendar-navigation`) — ท้าย toolbar ของปฏิทิน: ‹ Today › บนราง (`widgets::track`:
  พื้นเงียบ `layer_01`, สูงและโค้งเท่า segmented control) ข้าง view ทั้งห้าเป็น tab ที่กว้างเท่าชื่อของแต่ละอัน
  (`SegmentedControl::width(segments_width(…))` กับ `Kit::segments_fit_labels`) — ทั้งสองกลุ่มสูงเท่ากัน. หน้าต่างแคบจน tab
  จะบังชื่อหน้า → view พับเป็นปุ่ม "Week ⌄" บนรางเดียวกัน ที่เปิด rune-kit `Menu` ("View", ติ๊กที่แสดง; key `calendar-view-button`,
  `calendar-view-{name}`; `CalendarHalf::view_menu` นับใน `is_asking`) ก่อนชื่อจะถูกตัด เหมือน `ViewThatFits` ของเดิม. กฎ
  (`Views::fitting`) เป็น pure: ที่ที่ชื่อกับ view ใช้ร่วมกัน = ความกว้างของชื่อ + ที่ว่างของ toolbar (spacer ของ rune-kit
  `Toolbar` ที่ app อ่านด้วย `memo::layout_in_with` แล้วส่งมา) + ความกว้างของ view — คงที่ไม่ว่า view จะยืนแบบไหน เพราะชื่อหด
  ให้; tab เมื่อที่ที่เหลือหลังหัก tab ≥ ที่ชื่อต้องการทั้งบรรทัด (ก่อน layout ครั้งแรกเป็น tab); เมนูที่เปิดอยู่คงไว้แม้หน้าต่าง
  กว้างขึ้น — ไม่หายไปจากใต้มือจน `view_menu` ค้าง `is_asking` — แล้วเป็น tab เมื่อปิด. anchor ของ Go to Date… ที่ห่อชื่อ
  หดตามชื่อ (`shrink().min_w(0)`) ด้านซ้ายของ toolbar จึงไม่ล้นทับด้านขวา
- **นับ event ต่อวัน** (`busyness`) — `count` นับ event ที่ปฏิทินวาดบนแต่ละวันของช่วง (หลายวันนับทุกวันของมัน เฉพาะวันในช่วง;
  คำเชิญที่ปฏิเสธนับเมื่อแสดงอยู่เท่านั้น); `Busyness` เก็บผลของเดือนใน mini month (จุดใต้วัน) กับของปีแยกกันใน `Selector`
  จนปฏิทิน zone ช่วงวัน หรือตัวเลือกคำเชิญที่ปฏิเสธเปลี่ยน
- **Search Options** (`search::options`) — ปุ่มกรวยข้างช่องค้นเปิดฟอร์มแบบ search options ของ Google Calendar: Has the
  words, Who (ผู้จัดหรือแขก → `from:x OR to:x`), Doesn't have (`-คำ`), Date จาก–ถึง (`after:` วันแรก, `before:` วันหลังวันสุดท้าย).
  เปิดมาอ่านจากช่องค้น (`ore_calendar::search::Criteria::read`) — สิ่งที่ฟอร์มพูดไม่ได้ (`subject:`, `filename:`, OR อื่น) อยู่ใน
  Has the words ตามที่พิมพ์ — Search หรือ Return เขียนกลับเป็น operator (`Criteria::typed`) แล้วปิด, Reset ล้าง, Escape ปิดโดยไม่เขียน.
  `Index::search` ใช้ `after:`/`before:` เป็นช่วงวันของ event (series ตามครั้งแรกในช่วง; วันอย่างเดียวไม่มีคำยังไม่หาอะไร)
- **ค้น** (`search`) — ช่องค้น ("Search Events") อยู่หัว sidebar ของปฏิทิน เหนือ mini month กว้างเต็ม sidebar แบบเดิม (key
  `calendar-search`) toolbar จึงเหลือที่ให้ชื่อหน้ากับ view ในหน้าต่างแคบ; ค้นขณะพิมพ์; ระหว่างค้นผลแทนหน้า (และ
  aside): หัว "Coming Up" / "Past" ค้างบนสุด, แต่ละช่วงของวันมีบรรทัดวันจาง ๆ (เติมปีเมื่อไม่ใช่ปีนี้), แถวเป็น
  `listing::event` (key `calendar-found-{event_key}`); กดแถวเปิด event นั้นใน view ที่วาดมัน (`header::reveal`: เดือนกับปี →
  Day) พร้อมรายละเอียด จบการค้น และเก็บ view ที่เปลี่ยนไว้ — ทางเดียวกับคลิกการแจ้งเตือน (`reveal_event`); ไม่เจอ →
  "No Events Match “คำ”" พร้อมบอกว่าค้นแค่ปฏิทินที่แสดง. Escape ล้างช่อง ถ้าว่างแล้วก็ออกจากช่อง, Return ออกจากช่อง (ผล
  ยังอยู่), ปุ่ม × ล้าง. เดินหน้า (ก่อน/วันนี้/ถัดไป, เปลี่ยน view, mini month, `reveal`) ผ่าน `header::move_page` ซึ่ง
  จบการค้นก่อนเสมอ ผู้ใช้จึงเห็นหน้าที่ไปทันที. `Search` จำ `Index` ต่อ revision ของ store และ `Found` ต่อ (revision, คำ,
  นาที, zone, declined) ด้วย `Selector` — frame ที่ไม่มีอะไรเปลี่ยนไม่ค้นใหม่; `CalendarHalf::search_for` / `focus_search` ให้ app
  (scene, ⌘F)
  - ท้ายผล (`search::services`, key `calendar-search-services`, ในระยะอ่านของแถว; ใต้ข้อความเมื่อไม่เจอ) — event ก่อนที่ sync
    เก็บ: ยังไม่ถาม → ปุ่ม "Search Server for Older Events" (`calendar-search-older`) ที่ส่ง `service_searches` ให้
    `CalendarHost::search_services`; ระหว่างค้น → spinner + "Searching {account}…"; account ที่ล้ม → หนึ่งบรรทัดต่อ account
    ตามชนิด (ไปไม่ถึง, ขอถี่ไป, sign in ใหม่, ถูกปฏิเสธ, คำตอบอ่านไม่ได้) + "Try Again" (`calendar-search-again`); ครบ →
    "Searched {accounts} for older events.". ไม่แสดงเมื่อไม่มีคำที่ถามได้หรือไม่มี account ที่มีปฏิทิน; สถานะอ่านจาก
    `services_searched(words)` ทุก frame (คำใหม่ = ยังไม่ถาม). scene `calendar-search-older` (kickoff ของ demo)
- **คีย์และเมนู** (`keys`) — ตารางเดียว `[(Command, Keys)]` ที่หน้าต่างอ่านขณะครึ่งปฏิทินแสดง Settings แสดง และ menu bar
  เสนอ: view (d w m y a x ของ Google Calendar หรือ ⌘1–⌘6 ตามแบบ Apple Calendar), Today (t; ⌘T เป็น New Tab ทุกที่), Go to Date… (g, ⇧⌘T), หน้าก่อน/
  ถัดไป (k / j, ⌥⌘← / ⌥⌘→ บน Mac, Ctrl+PgUp / Ctrl+PgDn ที่อื่น, ← / →), Refresh Calendars (⇧⌘N), ความสูงของชั่วโมง (⌘+
  หรือ ⌘=, ⌘-, ⌘0; ทำเฉพาะ view ที่มีชั่วโมง), New Event (c, ⌘N; เปิดเมื่อมีปฏิทินให้ใส่), Save Event (⌘S; ชื่อ "Add Event" สำหรับ
  event ใหม่, เปิดเมื่อ `Panel::can_save`), Next / Previous Event (↓ หรือ Tab / ↑ หรือ ⇧Tab; ไม่อยู่ในเมนู — เลือก event ถัดไป/
  ก่อนหน้าในบรรดาที่หน้าวาดไว้ (`Shown`) ตามลำดับ `Drawn::step_from`: วันต่อวัน ทั้งวันก่อน แล้วตามเวลาเริ่มและชื่อ แต่ละ event
  ครั้งเดียวในวันแรกที่มันอยู่, ยังไม่เลือก → ตัวแรก/ตัวสุดท้าย; `scroll_into_view` ที่ที่มันถูกวาดก่อน และรายละเอียดที่เปิดอยู่ตามไป
  (`Browsing::pick_in_turn`); เลยปลาย → false แล้ว rune ส่ง Tab ต่อให้ focus เดินผ่าน control ของหน้าต่าง), Open Event (e, ⌘O,
  Return; เปิดเมื่อเลือก event ไว้และรายละเอียดยังไม่เปิด, เลื่อน event เข้ามาให้รายละเอียดห้อย), Edit Event (⌘E),
  Duplicate Event (⌘D), Join Video Call (⇧⌘J), Email Guests…, Accept / Maybe / Decline (ไม่มีคีย์ของตัวเอง: อยู่ในเมนู Event,
  `NONE` ไม่ขึ้นใน Settings), ย้าย (`Nudge`: ⌥↑ / ⌥↓ เร็ว/ช้าลง 15 นาที, ⌥← / ⌥→ วันก่อน/วันถัดไป ผ่าน `actions::nudge`
  — เปิดเมื่อ `actions::nudged` ให้เวลาใหม่: event ทั้งวันไม่ย้ายด้วยนาที), Delete Event (Backspace, Delete, ⌘⌫), Deselect
  Event (Escape; ไม่อยู่ในเมนู) — คำสั่งของ event ทำกับ event ที่เลือกผ่าน `Actions::of` ตัวเดียวกับรายละเอียดและเมนูของ event
  จึงเปิด/ปิดตรงกันทุกที่. ระหว่าง editor เปิด สิ่งที่จะเปลี่ยน event ที่เลือกไว้ข้างหลัง (Open, คำตอบ, ย้าย, Delete) รอ — ⌫ บน
  switch ที่ focus อยู่จึงไม่ลบ event; chord (⌘S) ทำงานแม้กำลังพิมพ์ คีย์เดี่ยวไม่ ส่วนคีย์ที่ไม่ได้กด ⌘ ⌃ หรือ ⌥ (ลูกศร, Tab,
  Return, ⌫) เป็นของช่องที่กำลังพิมพ์ (`command_for` ไม่ตอบ) และ ⌥ + ลูกศรช่องก็เก็บไว้เลื่อน caret. `takes(keys)` บอกหน้าต่างว่าคีย์ไหนเป็นของปฏิทิน (⌘N ของ New Message เป็นของ New Event
  ขณะครึ่งปฏิทินแสดง). `command_for(press, tx)`, `run(host, command, tx)`,
  `offers(host)` (ชื่อตามที่จะทำ: `stepping(kind, ±1)` = "Next Week", "Previous Four Weeks" ซึ่งลูกศรใน header ใช้เป็น
  tooltip ด้วย; เปิดเฉพาะเมื่อจะทำอะไร; คำตอบที่ตอบอยู่ติ๊ก), `shortcuts()` (กลุ่ม "Calendar")
- **ตัวเลือกสี** (`color_picker::ColorPicker`) — ที่เดียวที่ editor ของ event และ Calendar Settings เลือกสี: จุดสี 16 pt ในเป้า
  24 pt (เท่าปุ่มเล็ก) ที่ขึ้นบรรทัดใหม่ตามความกว้าง (`flex_wrap`), วงสีหมึก 2 pt รอบจุดที่เลือกวาดในที่ที่เป้าเว้นไว้ทุกจุด การเลือก
  จึงไม่ขยับจุดไหน, ทุกจุดบอกชื่อ ("Color 7") ทั้ง tooltip และ screen reader (`radio` ใน `radiogroup`), และนำหน้าได้ด้วยสีของปฏิทิน
  เอง (`lead`, key `…-color-own`: ไม่มี id ใน palette). ไม่มี `on_pick` = จุดจางและกดไม่ได้ (สิทธิ์ไม่ให้แก้สี)
- **Calendar Settings…** (`sidebar::calendar_settings`) — เมนูของแถวปฏิทินใน sidebar (หลังเส้นคั่น ก่อน Hide from List)
  เปิด sheet (rune-kit `Dialog`, key `calendar-settings`, ชื่อ = ชื่อของปฏิทินเอง, คำอธิบายของมันใต้ชื่อ) ที่แก้ค่าในรายชื่อ
  ของ account — ค่าเดียวกันบนเว็บและทุกเครื่อง: Name (ว่าง = ชื่อของมันเอง; Return บันทึก), Color (`ColorPicker` ด้วยสีของปฏิทินจาก
  palette ของ service; สีของมันเองที่ palette ไม่มีนำหน้า ให้กลับไปเลือกได้หลังเลือกสีอื่น; palette ว่าง = ไม่มีแถวนี้), Notifications (สำหรับ event ที่ใช้ notification ของปฏิทิน: เมนู `Select` ต่อหนึ่งอัน + ปุ่ม × และ Add
  Notification จนครบ 5 — อันใหม่ได้เวลาที่ยังไม่มีอันไหนใช้ `added_minutes`, email ที่ตั้งบนเว็บอยู่ครบ, อันที่ถูกตั้งให้ซ้ำวิธีและเวลากับอีกอันถูกบันทึก
  ครั้งเดียว (`Draft::edited` เหมือน alert ของปฏิทินใน `CalendarEdit::changes`); ไม่มีเมื่อเห็นแค่เวลาว่าง),
  แล้ว Remove Calendar… (เฉพาะปฏิทินของคนอื่น), Cancel, Save. กฎทั้งหมดอยู่ใน `CalendarEdit` (domain, test ได้โดยไม่มี UI):
  Save ส่ง `ChangeCalendar` หนึ่งอันต่อค่าที่เปลี่ยนจริง; Cancel, Escape และ × ไม่เปลี่ยนอะไร. สถานะของ sheet เป็น enum เดียว
  (`Stage`: Editing / Choosing(เมนูที่เปิด) / ConfirmingRemoval); Remove Calendar… ถามก่อน ("Remove “…”?", Cancel เป็น
  default) แล้วส่ง `RemoveCalendar`; ปฏิทินหรือ account ที่หายระหว่างเปิด sheet พา sheet ไปด้วย (`follow`); ออกจากครึ่งปฏิทินปิด sheet.
  scene `calendar-settings`, `calendar-settings-remove`
- **Add Calendar** (`sidebar::add_calendar`) — ปุ่ม (`icons::ADD_CALENDAR`, key `add-calendar-button`) ท้าย sidebar ข้างเฟือง
  Settings เปิด sheet (rune-kit `Dialog`, key `add-calendar`) ที่เพิ่มปฏิทินที่คนอื่นแชร์ให้ลงรายชื่อของ account ด้วย ID ที่ service
  รู้จัก (email ของเพื่อนร่วมงาน หรือ ID ในค่าตั้งของปฏิทินบนเว็บ; key `add-calendar-id`, Return เพิ่ม). ปุ่มปิดเมื่อไม่มี account
  ที่ Ore เก็บปฏิทินอยู่ (`calendar_status` เป็น `Some`); เมนู account (`add-calendar-account`) ขึ้นเมื่อมีมากกว่าหนึ่ง.
  ไม่ใช่ local-first โดยตั้งใจ: มีแต่ service ที่รู้ว่ามีปฏิทินนั้นและ account เห็นได้หรือไม่ — Add ส่ง `CalendarHost::add_calendar(account,
  id)` แล้วรอ ("Adding…" + loader, ช่องอ่านอย่างเดียว) จน app เรียก `calendar_added(account, id, result)`: ได้ → ปิด (ปฏิทินอยู่ใน
  รายชื่อแล้วและถูกอ่านต่อทันที), ไม่ได้ → `Callout` "The calendar wasn’t added" พร้อมเหตุผล (`add-calendar-refused`, ช่อง
  invalid) ลองใหม่ได้ และหายเมื่อพิมพ์. Cancel / Escape เลิกรอ ไม่ใช่เลิกขอ: ปฏิทินที่ service เพิ่มให้ภายหลังก็เข้ารายชื่อ; คำตอบที่
  ไม่ใช่ของสิ่งที่รออยู่ (account หรือ ID อื่น, มาหลังปิด) ไม่ทำอะไร. สถานะเป็น enum เดียว (`State::{Closed, Open { account, phase
  }}`, `Phase::{Typing { refused }, Choosing, Adding { remote }}`) กับ `step(&mut AddCalendar, Event) -> Effect`; ID ถูกตัดช่องว่าง
  หัวท้าย ว่าง = เพิ่มไม่ได้; account ที่หายพา sheet ไปด้วย (`follow`). scene `add-calendar`, `add-calendar-refused`
- **Go to Date…** (`go_to`) — กดชื่อหน้าใน toolbar (key `calendar-heading`, role button) g, ⇧⌘T หรือเมนู Calendar เปิดเดือนของ
  rune-kit `DatePicker` ใน `Popover` ใต้ชื่อ เปิดที่วันที่หน้าสร้างรอบ ซึ่งรับคีย์บอร์ด (`focus_when_shown`) ลูกศรจึงเดินจากวันนั้น
  และ Return เลือก; เลือกวัน → ปิดแล้ว `move_page(go_to(day))` ใน view เดิม; Escape หรือกดนอก popover ปิด. `GoToDate` ถือ
  `DatePickerState` ไว้แม้ปิด (picker ได้ยิน blur หลังปิดแล้วต้องหา state เดิมและคงปิด) + `open`; `CalendarHalf::open_go_to_date`
  เปิดโดยไม่ย้ายคีย์บอร์ดให้ scene `calendar-go-to-date`
- **รายละเอียดของ event** (`details`, key `calendar-details`) — กด event ที่ไหนก็ได้ (block, แถบ, เส้นในเดือน, แถวของ Schedule)
  เลือกมันและเปิดรายละเอียดใน popover ที่ห้อยจาก chip นั้น ไม่มี scrim: หน้ายังรับการกด — กด event อื่นเปิดของอันนั้นแทน กดชั่วโมง
  หรือวันว่างปล่อย event, Escape (`El::on_escape` ของ popover) ปิดรายละเอียดโดย event ยังเลือกอยู่ Escape อีกทีปล่อย
  - **ห้อยจากไหน** (`shown`) — ระหว่างวาด ทุก chip บอก `CalendarHalf::drew(id, key, Hang)` และ `Shown` จำที่แรกที่วาดแต่ละ
    event (`HashMap<EventId, Place>` ของหน้าที่วาด: `redraw(page)` ล้างต้น `view`, ระหว่างค้นหาเป็น None; `place(page, id)`
    ไม่ตอบเมื่อหน้าเปลี่ยนแล้วแต่ยังไม่ได้วาด) — รายละเอียดห้อยจากที่นั้น และคีย์บอร์ดเลือกได้เฉพาะ event เหล่านี้ (เดือนพับวันที่แน่นไว้,
    ปีวาดเฉพาะวันที่แสดงข้าง ๆ, editor ที่เปิดแทนที่วันข้างเดือน); `Hang::Beside` (block ใน Week, เส้นในเดือน,
    แถวของ aside) = `Placement::RightStart` กลับซ้ายเมื่อขวาไม่พอ, `Hang::Under` (แถบทั้งวัน/หลายวัน, แถวของ Schedule, block ใน
    Day ซึ่งห้อยใต้บรรทัดชื่อ `chips::title_key(key)` เพราะ block กว้างเต็มหน้า) = `Placement::BottomStart` กลับขึ้นเมื่อล่างไม่พอ;
    `popover::anchored` ของ rune-kit ดันให้อยู่ในหน้าต่าง. event ที่หน้าไม่ได้วาด (อยู่สัปดาห์อื่น, เดือนพับไว้ใน "N more") ไม่มี
    รายละเอียด — `Drawn::find(id)` หา occurrence จากที่หน้าจัดไว้ (`Occurrence::is(id)` เทียบโดยไม่สร้าง id ใหม่)
  - **ส่วนต่าง ๆ** (`details/sections.rs`) จากบนลงล่าง: สีและชื่อ (ขีดฆ่าเมื่อปฏิเสธ, เลือกข้อความได้), เมื่อไร (`words::when`:
    "Tuesday 8 December · 09:00 – 09:15", เติมปีเมื่อไม่ใช่ปีนี้ — หลายวันด้วย: "3 – 5 Mar 2027"; `words::range` ของ chip และ
    การเตือนไม่เติม เพราะวันอยู่ในบริบทแล้ว), ซ้ำอย่างไร (`describe::repeats` ใน zone ของ series), zone ของ
    มันเองเมื่อ offset ต่างจากของผู้ใช้; แล้วเฉพาะเมื่ออ่านได้ (`Look::readable`: ปฏิทินให้มากกว่าว่าง/ไม่ว่าง — กฎเดียวกับที่
    block เขียน "Busy" และไม่เขียนที่): ปุ่ม Join (เป็นปุ่มหลักตั้งแต่ 10 นาทีก่อนเริ่มจนจบ) + ที่อยู่ของ call + เบอร์ dial-in
    เป็นลิงก์ที่โทร (PIN ต่อท้ายเป็นข้อความจาง ไม่ใช่ส่วนของลิงก์), ที่ (ลิงก์เมื่อเป็นที่อยู่ web, mail หรือ tel: web แสดง host,
    mail และ tel แสดงที่อยู่ — `words::address`; ไม่งั้นข้อความกับปุ่มแผนที่ Apple Maps บน Mac / Google Maps ที่อื่น), แขก (สรุปคำตอบ, 8 คนแรก + "and N more", ห้อง
    ไม่นับเป็นแขก, ผู้จัดและ optional มีป้าย, เครื่องหมายคำตอบสีของ Scheme), notes (`notes::read` จำต่อข้อความด้วย `Selector`,
    ลิงก์ใน rich text, web address และเบอร์โทรที่เขียนเป็นข้อความ), ไฟล์แนบ; แล้วปฏิทิน ("Also on …", "Organized by …") และการเตือนแบบ popup ไม่ซ้ำ
  - **ท้าย** (`{KEY}-footer`, มีเมื่อมีอะไรให้ทำ) — "Going?" + `SegmentedControl` Yes / Maybe / No (`{KEY}-going`, เฉพาะคำเชิญที่
    ปฏิทินนี้ตอบได้; ยังไม่ตอบ = ไม่มีอันไหนเลือก) แล้วแถวปุ่มไอคอน: Email Guests (`{KEY}-email`: ปิดรายละเอียดแล้ว
    `CalendarHost::write(Prefill)` ถึงแขกยกเว้นตัวเองและห้อง หัวเรื่องเป็นชื่อ event จาก account ของปฏิทิน) — ก่อนหน้านั้น
    Edit Event (`{KEY}-edit`) และ Duplicate Event (`{KEY}-duplicate`) ซึ่งปิดรายละเอียดให้ editor — Delete Event
    (`{KEY}-delete`) และ Open in Google Calendar (`{KEY}-open`, `event.link`) ชิดขวา
  - **ลิงก์** — ทุกลิงก์ (Join, ที่, notes, ไฟล์) ผ่าน `details::press`: `LinkCheck::of(href, ข้อความที่ลิงก์เขียน)` ของ ore-core
    ตัวเดียวกับในเมล — ไม่มีอะไรน่าสงสัยเปิดทันทีด้วย `CalendarHost::open_link` (mailto → composer ของ Ore, tel → แอปโทร), ไม่งั้น
    `CalendarHalf::link_check` ถือไว้และ `overlays` วาง `LinkCheckDialog` (`calendar-link-check-dialog`, `-open`, `-cancel`)
    ระหว่างนั้น `is_asking`; ไปเมล (`dismiss`) ปิดทั้งรายละเอียดและคำถาม
  - **เข้ามาในจอ** — ตัวรายละเอียดมี key ตาม event (`calendar-details-body-{event_key}`) จึง mount ใหม่ทุกครั้งที่เปิดกับ event
    อื่น: เริ่มที่บนสุดเสมอ และ `on_mount` ขอ `scroll_into_view(place.key)` ให้ event ที่มันห้อยอยู่เข้ามาในจอแค่พอ (การแจ้งเตือน
    ของ event ในสัปดาห์ที่แสดงอยู่แต่เลื่อนไปที่อื่น); ถ้า grid ชั่วโมง mount ใน frame เดียวกัน (มาจากผลค้น เดือน หรือปี) grid จัดกลาง
    เอง — rune ทำคำขอ reveal ตามลำดับ tree ก่อนคำขอ offset ทั้งหมด `scroll_to_y` ของ grid จึงจะทับ reveal ของรายละเอียด
  - scene `calendar-details` (design review ของ demo ห้อยข้าง block ในสัปดาห์ของมัน), `calendar-details-invitation` (planning ที่
    ยังไม่ตอบ: Going? ท้ายรายละเอียด)
- **สิ่งที่ทำกับ event ได้** (`actions`) — `Actions::new(occurrence, calendar)` / `Actions::of(store, id)` ตัดสินครั้งเดียวจาก
  `Permissions::of` ว่าทำอะไรได้: `call` (ที่อยู่ของ video call ที่อ่านได้), `email` (`Prefill` ถึงแขก), `answer` (คำตอบตอนนี้
  เมื่อปฏิทินนี้ตอบได้), `may_delete`, `may_edit` (แก้รายละเอียด หรือแค่สีและการเตือนของตัวเอง), `may_duplicate` (อ่านได้และมี
  ปฏิทินให้ใส่สำเนา), `may_move` (แก้รายละเอียดได้: ลากและ ⌥ + ลูกศรได้ — `actions::may_move(occurrence, store)` ให้ view ถาม
  ทีละ chip), ซ้ำหรือไม่ และ `hosting` (ผู้ใช้จัดและมีแขก) — รายละเอียด, ตารางคีย์ และเมนูของ event อ่านจากที่เดียวกัน.
  `new_event` (วันที่หน้าไป), `new_event_from` (เวลาที่ให้: ดับเบิลคลิกบนชั่วโมง), `edit` (ไม่เปิดซ้ำเมื่อ editor แก้ event นั้น
  อยู่แล้ว) และ `duplicate` สร้าง `Draft` แล้วเปิด editor (id ของ event ใหม่และ call มาจาก `CalendarHost::random`: app สุ่มจาก
  ระบบ, test นับขึ้น); `respond` / `delete` / `reschedule` (เวลาใหม่ของการลากและ `nudge`) เริ่มคำถาม (`asking`), `join` เปิด
  ลิงก์ผ่าน `details::press` (ตรวจลิงก์ก่อน), `email_guests` ปิดรายละเอียดให้ composer
- **ถามก่อนเปลี่ยน** (`asking`) — `Pending::{Delete, Respond, Save(Save)}`: การบันทึกจาก editor ถามแบบเดียวกับการลบ — event
  ใหม่ถามแค่ "Send invitations to the guests?" เมื่อมีแขก, แก้ instance ของ series ถาม This / This and Following / All Events
  (เปลี่ยนการซ้ำ: This and Following / All Events), ย้ายปฏิทินย้ายทั้ง series; แขกถูกถามเมื่อ `Draft::concerns_guests`.
  state machine `Asking` (`Nothing` / `Scope { pending, then_notify }` / `Notify { pending, scope }`)
  กับ `step(&mut Asking, Event) -> Option<CalendarIntent>`: `Start { pending, repeats, guests }` → event ซ้ำถาม scope ก่อน
  (ลบ: This / This and Following / All Events; ตอบ: This / All Events ซึ่งตอบทั้ง series ภายใต้ `EventId::whole`), ลบ event ที่
  ผู้ใช้จัดและมีแขกถามว่าจะบอกแขกไหม (Cancel / Don't Send / Send); ไม่มีอะไรต้องถามได้ intent ทันที (event เดี่ยว = All Events).
  คำตอบที่ไม่ได้ถาม (`Notify` ระหว่างถาม scope) ไม่ทำอะไร, การเปลี่ยนใหม่แทนอันที่รอ, Cancel / Escape / ไปเมล (`dismiss`)
  ทิ้ง; intent ไปที่ `CalendarHost::change_calendars` และการลบปล่อย event ที่เลือก. dialog `calendar-asking-scope-dialog` /
  `calendar-asking-notify-dialog` (ปุ่ม `calendar-asking-{this,following,all,cancel,send,dont-send}`; Cancel เป็นปุ่ม default
  ของคำถาม scope, Send ของคำถามแขก). scene `calendar-delete-series` (ลบ 1:1 รายสัปดาห์ของ demo)
- **เมนูของ event** (`event_menu`) — คลิกขวา chip ใดก็ได้เลือก event นั้น (ปิดรายละเอียดของมัน) แล้ววาง `context_menu` ที่จุดกด
  (`EventMenu { id, at }` ใน `CalendarHalf`, overlay เท่านั้น): Open, Edit, Duplicate, Join Video Call, Email Guests…, Accept /
  Maybe / Decline (ติ๊กคำตอบตอนนี้), Delete Event (danger) — เฉพาะที่ `Actions` บอกว่าทำได้ (วันหยุดที่อ่านอย่างเดียวมี Open
  กับ Duplicate ซึ่งสำเนาไปอยู่บนปฏิทินของผู้ใช้); key
  `calendar-event-menu-{open,edit,duplicate,join,email,accept,maybe,decline,delete}`. `calendar::follow` (แอปเรียกหลังทุก
  การเปลี่ยนปฏิทิน: ของผู้ใช้, Undo, sync, account ที่ลบ) ปล่อยสิ่งที่หายไปจากสายตา — event ที่เลือก พร้อมรายละเอียดและเมนูของมัน
  เมื่อ event หายหรือปฏิทินของมันซ่อน event (`Calendar::is_shown`), เมนูของปฏิทินที่ไม่อยู่ในรายชื่อแล้ว — จึงไม่มีเมนูที่วาดไม่ได้
  ค้าง `is_asking` และไม่มีคีย์ไปถึง event ที่มองไม่เห็น
- **Editor** (`editor`, key `calendar-editor`) — panel กว้าง 43 grid ข้างหน้า (แทน list ข้างหน้า) ที่เพิ่มหรือแก้ event: แสดง
  `Draft` และส่งการแก้ของผู้ใช้ให้มัน กฎอยู่ใน domain ทั้งหมด. เปิดจากปุ่ม + ใน toolbar (`header::new_event_button`, key
  `calendar-new-event`, tooltip บอกคีย์), c / ⌘N, ปุ่ม Edit / Duplicate ในรายละเอียด, เมนูของ event และเมนู Event; เปิดแล้ว
  รายละเอียดปิด
  - **เปิดอยู่ไหม** — state machine `Editing` (`Closed` / `Open(editor)` / `Discarding { editor, then }`) กับ `step`: เปิด event
    อื่นหรือปิดขณะมีการแก้ ถาม "Discard your changes to this event?" (Discard Changes / Keep Editing) ก่อน `then` (`Close` หรือ
    `Open(next)`); `Done` (intent ที่ทำแล้วบันทึกหรือลบ event ของมัน: `Panel::settle`) ปิด; ไปเมล (`dismiss`) คงการแก้ไว้
  - **ส่วนต่าง ๆ** (`editor/sections.rs`, `when.rs`, `guests.rs`, `reminders.rs`) จากบนลงล่าง: ชนิด (เฉพาะ event ใหม่บนปฏิทิน
    ที่รองรับ), ชื่อ (Return บันทึก), When (All day, Starts / Ends เป็น `DateField` ที่ยืดตามที่เหลือข้าง `TimeField` กว้างคงที่,
    Repeat, "Part of a repeating event", zone ที่เขียนเมื่อต่างจากของผู้ใช้), Calendar (ปฏิทิน + `ColorPicker`: สีของปฏิทินนำหน้าสี event 12 สีของ Google), Details
    (ที่, Google Meet, notes), Guests (ช่องพิมพ์ที่อยู่ — คำแนะนำและ error ใต้ช่อง, ลบ/optional ต่อคน, Find a Time, แล้ว "Guests can": Modify event / Invite others / See guest list เมื่อ `change_guest_permissions` — `Draft::set_guest_permissions` ให้คนที่แก้ได้ชวนและเห็นแขกได้ด้วยเสมอ สองช่องนั้นจึงติ๊กค้างและกดไม่ได้), Notifications, ว่าง/ไม่ว่างและใครเห็น;
    ป้ายหน้าแถวกว้าง `LABEL_WIDTH` ทุกแถวเท่ากัน. สิ่งที่สิทธิ์ไม่ให้แก้ปิดอยู่พร้อมบรรทัด `read_only_reason`
  - **ท้าย** — Delete (event ที่มีอยู่และลบได้), Cancel, Add / Save (`editor::save`: เวลาที่พิมพ์ค้างและแขกที่พิมพ์ไว้เข้า draft
    ก่อน ที่อยู่ที่ผิดหยุดการบันทึก แล้ว `asking` ถาม; editor ปิดเมื่อ intent ทำแล้วเท่านั้น — `CalendarHost::change_calendars`
    คืน false เมื่อถูกปฏิเสธ (เช่น event ถูกลบที่อื่นระหว่างแก้) editor จึงยังเปิดพร้อมที่เขียนไว้ขณะผู้ใช้ได้ยินเหตุผล; ยัง Cancel
    คำถามได้โดย editor ยังอยู่; เปิดเมื่อ
    `Editor::can_save` = ใหม่ มีการแก้ หรือมีแขกที่พิมพ์ค้าง — ปุ่มและ Save Event ในเมนูอ่านจากที่เดียวกัน)
  - **คีย์บอร์ด** — Escape (`El::on_escape` ของ panel) ปิด (ถามก่อนเมื่อมีการแก้); ปิดแล้ว focus กลับไปที่ปุ่ม + (`focus_return`)
    ไม่ใช่ช่องค้นข้าง ๆ คีย์ของปฏิทินจึงใช้ได้ทันที (⌘Z เอาการเพิ่มคืน). handler ของช่องอ่านข้อความ**ก่อน** `change` เพราะ
    `edit` ยก editor ออกจาก host ระหว่างแก้ (`mem::take`)
  - **สิ่งที่วางเหนือหน้าต่าง** — `Over::{Nothing, Menu(menu), CustomRepeat(repeat), FindingTime(finding)}`: เมนูที่เปิด, sheet
    ที่สร้างการซ้ำ หรือ Find a Time อย่างใดอย่างหนึ่ง (ไม่ใช่ `Option` หลายตัว); ระหว่างนั้น `is_asking` และไปเมล (`dismiss`)
    ปิดเหมือน Cancel
  - **Custom Repeat** (`editor/custom_repeat.rs`, key `calendar-editor-custom-*`) — "Custom…" ท้ายเมนู Repeat (หรือ
    `ore_feature_calendar::custom_repeat`) เปิด dialog กว้าง 54 grid บน `CustomRepeat` ของ event: Repeats (segmented Daily /
    Weekly / Monthly / Yearly), Every (`NumberField` + stepper + หน่วยตามจำนวน), On (รายสัปดาห์: ปุ่ม toggle 7 วันเริ่มจากวันแรก
    ของสัปดาห์ที่ผู้ใช้ตั้ง ตัวอักษรเดียว ชื่อเต็มให้ assistive technology; รายเดือน: radio "On day 9" / "On the second
    Wednesday" ป้ายตรงกับตัวเลือกแรก — `labelled_choices`), Ends (Never / On Date / After แล้ว `DateField` ตั้งแต่วันแรก หรือ
    จำนวนครั้ง), และคำของการซ้ำใต้แถว. Done ให้ draft (`set_custom_repeat`), Cancel / Escape / ×  ไม่เปลี่ยนอะไร; picker ของวันที่
    วางเหนือ dialog (สร้างใส่ `over` แล้ว `layer.extend` หลัง dialog เหมือน Settings)
  - **คำแนะนำแขก** (`editor/suggestions.rs`, key `calendar-editor-guest-suggestions`) — แต่ละตัวอักษรในช่อง Guests ถาม
    `CalendarHost::people_matching(typed, limit)` (`ore_feature_calendar::type_guests` พิมพ์แทนผู้ใช้ใน scene) ได้คนที่อาจหมายถึง
    8 คน ไม่นับคนที่อยู่ในรายชื่อแล้ว (`Draft::lists`) เป็น `PopupList` ใต้ช่อง กว้างเท่าช่อง (ขึ้นเหนือเมื่อข้างล่างไม่พอ;
    `non_blocking_dismiss`: กดที่อื่นได้เลยโดยรายการปิดเอง). state `Suggesting::{Hidden, Shown { people, active }}` แยกจาก `Over`
    เพราะไม่ได้บังหน้าต่าง: menu bar และ `is_asking` ไม่เปลี่ยน. คีย์ของช่อง (`on_key`): ↓/↑ เลื่อนแถวที่เลือก (วน, แถวแรก
    เลือกไว้), Return เชิญคนนั้นทันทีด้วยชื่อ (`choosing_entry` แล้ว `add_typed`: ที่พิมพ์ไว้ก่อนหน้าเข้าด้วย ช่องว่าง), Escape
    ปิดรายการโดยกินคีย์ (editor ยังอยู่จนกด Escape อีกครั้ง), Tab ปิดแล้วปล่อยให้ focus ไปต่อ; ระหว่าง IME composing หรือกด
    ⌘/⌃/⌥ ไม่ยุ่ง. ช่องบอก assistive technology ด้วย `auto_complete(List)` + `active_descendant` ของแถวที่เลือก; แถวหาคนด้วย
    address ที่จับไว้ตอนวาด ไม่ใช่ลำดับ. ปิดเมื่อเลือก, ไปเมล (`dismiss`) หรือข้อความไม่มีส่วนที่กำลังพิมพ์
  - **Find a Time** (`editor/find_time.rs`, key `calendar-editor-find-*`) — ปุ่ม "Find a Time" (`icons::GUESTS`, key
    `calendar-editor-find-button`) ท้ายส่วน Guests เมื่อ event มีแขกและผู้ใช้แก้เวลาได้ (`account_to_ask`: account ของปฏิทิน
    ของ event) หรือ `ore_feature_calendar::find_time` เปิด dialog กว้าง 80 grid ที่วันของ event: ตัวเลื่อนวัน (Previous / Next
    Day, key `previous` / `next` / `day`), ชั่วโมงตามเวลาทำงานของผู้ใช้ (`CalendarChoices::working_hours` ขยายด้วย
    `hours_on`; เกิน 12 ชั่วโมงเขียนป้ายเป็นระยะ), แถวละคน — You (`my_busy`) แล้วแขกแต่ละคน (key `you`, `guest-{email}`) เป็น
    แถบของวัน (`{row}-day`): เวลาไม่ว่างเป็นสีเน้นจาง, ไม่ได้แชร์เป็นลายทาง (`look::striped`, tooltip "Their calendar isn’t
    shared with you"), ยังไม่รู้เป็นแถบว่าง, เวลาของ event ตีกรอบทับ; ป้ายของแถบบอก assistive technology เป็นคำ ("Ploy Srisuk:
    busy 09:00 – 10:00", "not shared", "free all day", "not known yet"). ใต้แถว (`suggestions`, สูงคงที่): loader ระหว่างถาม,
    เหตุผลเมื่อถามไม่ได้ (`role alert`), ไม่งั้น "Everyone is free" กับช่องแรกที่ทุกคนว่าง 4 ช่อง (`free_slots`; วันนี้ไม่ก่อน
    ตอนนี้) เป็นปุ่ม pill (key `slot-{วินาที}`, ช่องที่ event อยู่เป็นปุ่มหลักและ pressed) หรือ "No time everyone is free in these
    hours."; กดแล้ว event ย้ายไปที่นั่น (`move_to`) โดย sheet อยู่ต่อให้ลองวันอื่นจน Done / Escape / ×. ท้าย: "Times show as
    busy only for calendars shared with you."
    - state machine `FindingTime { account, day, guests: Guests::{Asking(query), Known(times), Failed(why)} }` กับ
      `step(&mut FindingTime, Event::{Show { day, query }, Answered { query, result }}) -> Effect::{None, Ask { account, query }}`:
      ทุกวันที่แสดงถาม service ของ account ใหม่ (`CalendarHost::find_busy`); คำตอบรับเฉพาะของคำถามที่กำลังถามและของ account
      ของ sheet (`busy_found`) — คำตอบของวันที่ผู้ใช้ไปแล้วถูกทิ้ง; ไม่มีใครให้ถาม = `Known` ว่างทันทีโดยไม่ถาม. เวลาที่บันทึก
      ของ event ถูกเอาออกจากเวลาของแขก (`FreeBusy::excluding`): ปฏิทินของเขานับมันเป็นไม่ว่างอยู่แล้ว
  - scene `calendar-editor-new` (event ใหม่วันนี้), `calendar-editor-edit` (design review ของ demo), `calendar-editor-custom-repeat`
    (sheet บน event ใหม่), `calendar-editor-guests` ("ore" ในช่องแขกของ event ใหม่), `calendar-find-a-time` (Find a Time บน design
    review: Ploy และ Mika จากปฏิทินที่แชร์, Anan ไม่ได้แชร์)
- **ลาก** (`dragging`) — event ที่ย้ายได้ (`may_move`) ลากใน Day/Week ข้ามวันและลงชั่วโมงทีละ 15 นาที ขอบล่างของ block ในวันที่
  มันจบ (`{key}-end`, cursor ResizeNs, กดเฉย ๆ ยังเปิดรายละเอียด) ยืด/หด, แถบทั้งวันข้ามวันอย่างเดียว, ใน Month ข้ามวันและลง
  สัปดาห์โดยคงเวลาของวัน; ลากบนชั่วโมงที่ว่างวาด event ใหม่ที่เปิดใน editor และดับเบิลคลิกวาง event ยาว `default_event_minutes`
  ที่ต้น 15 นาทีนั้น. state machine `Dragging` (`Still` / `Pressed(Grip)` / `Moving { id, days, minutes }` / `Lengthening { id,
  minutes }` / `Drawing { day, from, to }`) กับ `step(&mut Dragging, Event) -> Option<Effect>`: `Press(Grip::{Event, End,
  Hours})`, `Travel` (วัน สัปดาห์ และนาทีจากจุดกด ตาม `Scale` ของ view — ยังเป็นการกดจนไปครึ่ง 15 นาทีหรือครึ่งวัน), `Release {
  clicks }`, `Cancel` (Escape) → `Effect::Lifted` (ปิดรายละเอียดและเมนูของ event), `Drop` (`moving::{moved, lengthened,
  drawn}` แล้ว `actions::reschedule` ผ่านคำถามเดียวกับ editor หรือเปิด editor ของ event ที่วาด), `Place` (ดับเบิลคลิก →
  `moving::quarter_start` → `actions::new_event_from`); ระหว่าง editor เปิดไม่มีอะไรถูกกด; `Travel` ที่จะพา event ออกนอกหน้าทั้งตัว
  ไม่ถูกรับ (`stays_on_page`) — ghost หยุดที่ที่สุดท้ายที่หน้าแสดง ไม่ใช่ไปวางที่มองไม่เห็น. Rune ส่ง drag ให้ element ลึกสุดที่มี
  handler เท่านั้น: block ที่ย้ายไม่ได้จึงไม่ส่งการลากต่อให้คอลัมน์. ระหว่างลาก ตัวเดิมจาง (`dragging::held`, cursor Grabbing)
  และ ghost (`Dragging::ghost`: สำเนาที่เวลาใหม่ หรือ event ไม่มีชื่อบนปฏิทินที่ event ใหม่ไป) ลอยขึ้น (`chips::lifted`: พื้น
  `bg_base` + เงา raised, key `lifted-{day}`, `lifted-all-day`, `lifted-{วันแรกของสัปดาห์}`): ในชั่วโมงอยู่ที่ช่องของตัวเดิม
  เมื่อเริ่มที่เดิม (ยืด/หด) ไม่งั้นเต็มวัน, ในเดือนอยู่แถวแรกที่ว่างทุกวันของมัน (`MonthRow::free_row`) ไม่งั้นแถว "N more" —
  ไม่บัง event อื่น. `chips::{block_shape, bar_shape, line_shape}` วาดรูปร่างอย่างเดียว `chips::presses` ใส่การกด (เปิด, เมนู)
  ให้ chip และขอบ. scene `calendar-drag-move`, `calendar-drag-end`, `calendar-drag-draw`, `calendar-drag-month` (design review
  ของ demo)
- **screen reader** — chip ทุกแบบ (`chips::picks`) เสนอ action ของมันเองนอกจากเปิด (`chips/spoken`, `El::a11y_action`): Edit
  เมื่อ `actions::edits`, Move 15 Minutes Earlier/Later และ Move to the Day Before/After เฉพาะที่ย้ายมันได้จริง
  (`actions::nudged_from`: event ทั้งวันย้ายได้แค่ทีละวัน), Delete เมื่อลบได้ — แต่ละอันเลือก event ก่อนแล้วไปทางเดียวกับเมนู
  Event และ ⌥ + ลูกศร (`actions::{edit, nudge, delete}` ผ่านคำถาม); test กดผ่าน `Runtime::accessibility_action`
- **Escape** — ระหว่างลากวางคืนที่เดิม; ไม่งั้นปิด editor (ถามก่อนเมื่อมีการแก้), ปิด list ข้างหน้า (`El::on_escape` บน aside: ทำงานไม่ว่า focus อยู่ตรงไหน
  ในนั้น), ปิดรายละเอียด, แล้วปล่อย event ที่เลือก (Deselect Event ในตารางคีย์)
- **key** — event ทุกที่ใช้ `when::event_key`; view ที่วาด event เดียวหลายครั้ง (เดือน: ทุกสัปดาห์ที่แถบไปถึง, Schedule: ทุกวัน,
  Day/Week: ทุกวันที่ event ข้ามเที่ยงคืนไปถึง) ใช้ `when::event_key_on(id, day)`; บรรทัดแรกของ block = `chips::title_key(key)`

## คำเชิญในเมล (`reader/invitation`, `app/invitations`)

เมลที่มีไฟล์ปฏิทิน (`Attachments::invitation`: `text/calendar` ก่อน แล้ว `application/ics` หรือชื่อ `.ics`, เล็กกว่า
`LARGEST_INVITATION` 1 MiB) แสดงการ์ดเหนือเนื้อหา: หัวเรื่อง (ชื่อ event; "Cancelled: …" ขีดฆ่าชื่อ; คำตอบของแขก "Nok
accepted: …" / "might come" / "declined"; "… proposes another time" ของ COUNTER), เมื่อไร (`words::when` ใน zone ของผู้ใช้
· การซ้ำแบบ `describe`), สถานที่, "Organized by …" (ไม่ใช่ใน REPLY/COUNTER ที่ส่งถึงผู้จัดเอง), "Clashes with A, B and 3
more" (event ของผู้ใช้เองที่ทับ, สี warning ของ Scheme; ไม่ใช่ใน REPLY) แล้วแถวท้าย: คำเชิญให้มา (REQUEST ที่ไม่ยกเลิก) ที่
ปฏิทินมีและตอบได้ = "Going?" + Yes / Maybe / No (SegmentedControl แบบเดียวกับรายละเอียดของปฏิทิน, คำตอบเดิมถูกเลือก) →
`ReaderHost::answer_invitation(target, response)` → `CalendarIntent::Respond` (ไม่มี notice: คำตอบแสดงเองบนการ์ดและปฏิทิน);
ปฏิทินยังไม่มี = "Not on your calendar yet"; มีแต่ตอบไม่ได้ = ไม่มีแถว. key `reader-invitation-{id}` (+ `-headline`, `-when`,
`-location`, `-organizer`, `-clashes`, `-going`, `-missing`)

- **อ่าน** (`app/invitations`, `Invitations`) — เริ่มเมื่อ body ของเมลที่แสดงอ่านแล้วเท่านั้น (ไฟล์ของเมลที่อ่านทั้งฉบับมาพร้อม body
  จึงอยู่บน disk หรือใน journal แล้ว): `Kept::{Fetching, Reading, Shown, Unreadable}` ต่อเมล; ไฟล์ขอจาก disk thread
  (`Job::Invitation` → `Done::Invitation`), อ่านเป็น `Invitation` บน worker (`Workers`, "ore-read-invitation"; `ical::text_of`) หรือทันทีเมื่อ worker เริ่มไม่ได้; disk อ่านไม่ได้ = บอกเหตุผลใน notice
- **ตรงกับปฏิทิน** — `standing` คำนวณตอนแสดงและใหม่ทุกครั้งที่ `calendars.revision()` เปลี่ยน (ไม่มีการรอแล้วดูซ้ำ: ตอบไปแล้ว,
  sync เอาสำเนามา หรือ event ที่ทับเปลี่ยน การ์ดก็ตามเอง); คำเชิญให้มาที่ปฏิทินยังไม่มี ทำให้ account ของมันถูก "รอ" ครั้งเดียว
  (`take_awaited` → `App::await_invitation` → `Event::Invited` ของ worker ปฏิทิน: full pass ทันที)
- **ปล่อย** — เมลที่ reader ไม่แสดงและ `Bodies` ไม่เก็บ body แล้วถูกลืม; zone ของครึ่งปฏิทินเปลี่ยน = อ่านใหม่ทั้งหมดใน zone ใหม่
- demo: เมล "Invitation: Sprint review" ของ account demo (`demo::SPRINT_REVIEW`, `SPRINT_REVIEW_AT`) มีสำเนาที่ยังไม่ตอบบน
  ปฏิทินของ account; scene `reading-invitation`

## อัปเดต Ore (`ore-update`, `settings/updates`, `app/updates`)

ใช้ updater ของ Rune เอง (`rune-update`) แบบที่ opencode ใช้: lifecycle (ดู → ดาวน์โหลด → เช็ก → พร้อม → ใส่ → เปิดใหม่) เป็น state
machine ของ `rune_update::machine` ทำงานบน worker ของมัน; Ore แค่ตั้งค่า, วาดสถานะ และทำสิ่งที่ updater ฝากหน้าต่างไว้ (quit เพื่อ
อัปเดต, บอกเมื่อใส่ไม่ได้)

- **feed** — `https://updates.khonlabs.com/ore/stable/latest.json` (`schema: 1`, app `ore`, artifact `desktop`, channel `stable`;
  repo `khonlabs/updates`, ไฟล์ดาวน์โหลดอยู่ที่ GitHub release ของ ore-rune): ทุก target มี Ed25519 signature ของ key Khon Labs
  (`ore_update::PUBLIC_KEYS`, `SignatureMode::Required`) และ `sequence` ห้ามถอย (`enforce_monotonic_sequence`); secret half คือ
  `ORE_UPDATE_SIGNING_KEY` ของ workflow (เก็บ offline ด้วย), เปลี่ยน key = ใส่ key ใหม่ข้าง key เดิมก่อน แล้วค่อยถอด key เดิม
  เมื่อไม่มี copy ที่เชื่อแค่ key เดิมเหลือแล้ว. targets: `darwin-aarch64` (zip ของ Ore.app, แตกด้วย
  ditto), `macos-arm64-dmg` (ดาวน์โหลดเองเมื่อ app แทนตัวเองไม่ได้), `windows-x64` (zip: `ore.exe` + notices), `windows-x64-setup`,
  `linux-x64-appimage`. `release.json` เดิมยังเขียนต่อเป็นสะพานให้ copy ก่อนย้ายมา `rune-update`
- **`ore-update`** — แค่ config ของ Ore: `Copy` (bundle id, version, folder `Updates/` ใน cache) → `UpdaterConfig` (ดูครั้งแรก 10 s
  แล้วทุก 1 ชม., ใส่ตอน quit, ไม่ใส่เองตอนพร้อม), `TrustPolicy` (Apple/Windows publisher ยัง `Disabled` เพราะ release ยังไม่ sign),
  store ไฟล์ `Updates/updater.json`; `platform` สร้างตาม OS บน worker: `MacPlatform` (สลับ Ore.app ทั้ง bundle หลังเช็ก
  codesign + bundle id + version), `Linux` (AppImage), `windows::platform`; `run_if_asked` ต้นสุดของ `run()` ส่ง process ให้ helper
  ของ Rune (`--apply-update`, Windows: `--install-windows` / `--uninstall` ด้วย)
- **Windows** — ติดตั้งด้วย installer ของ Rune เอง (`rune bundle --format win-setup`: `setup.exe` = `ore.exe` + overlay ของ release,
  feature `win-install`): `%LOCALAPPDATA%\Programs\Ore`, `install.json`, entry `com.khonlabs.ore` ใน Apps (= AUMID ของ notification),
  `ore.exe --uninstall`; อัปเดตสลับทั้ง folder. Ore ทำเองอีกสองอย่าง (`ore-update/src/windows.rs`): copy ที่ Inno Setup เคยติดตั้ง
  ถูกรับมา (register แบบ installer ของ Rune, ลบ entry `{ACF9B1AC-…}_is1` และ `unins000.*`) ก่อน swap ครั้งแรกจะทิ้ง uninstaller;
  และลงทะเบียน Ore เป็นแอปเมลใน Default apps (`Ore.mailto`, `Capabilities`, `RegisteredApplications`) ทุกครั้งที่รันจาก install,
  ลบออกตอน `--uninstall`
- **`Updates` (features/settings)** — ไม่ใช่ state machine แล้ว: ข้อมูลที่ app ฉายมาให้วาด `Phase` = Idle(Last) / Checking /
  Downloading { version, done } / Ready / Installing / Installed / Download; `Last` = Unknown / Latest / Failed. แถวมี progress bar
  (`rune_kit::Progress`, สูง 4 pt สี `bg_accent`, sweep เมื่อยังไม่รู้ขนาด) ระหว่างดาวน์โหลดพร้อม %; `Updates::offer` → `UpdatesOffer`
  (`Check`, `Wait`, `Restart`, `Installing`, `Download`) ที่เดียวที่แถว ปุ่มท้าย sidebar และเมนู Ore อ่าน; Restart to Update และ
  Download เรียก `SettingsHost::install_update` เหมือนกัน (updater รู้ว่าต้องใส่หรือเปิดลิงก์ดาวน์โหลด)
  - **ปุ่มท้าย sidebar (`settings::update_button`)** — แสดงเฉพาะเมื่อมีตัวใหม่รอผู้ใช้: Restart to Update, Installing Update…
    (Loader), Download Update; ระหว่างดูหรือดาวน์โหลดไม่มีอะไร; tooltip คือประโยคเดียวกับแถว; GhostMuted
  - **เมนู Ore (`Action::Updates`)** — Restart to Update เมื่อ `Restart` ไม่งั้น Check for Updates… ซึ่งเปิด Settings › General แล้วดูทันที
- **`Updating` (app/updates)** — ถือ `UpdaterService`; `phase(snapshot, last)` ฉาย `View` เป็น `Phase` (Starting/Disabled → ไม่มีแถว;
  Error ที่ผู้ใช้ไม่ได้ขอ → แสดง `last` เดิม เช่นตอน offline); ticket ของ Check Now (`asked`) และของ install (`taking`): คำตอบ
  error ของ look ที่ขอ → `Last::Failed`, install ล้ม → `tx.cancel_quit()` + `Notice::Problem`; `take_handoff_quit` →
  `fast_exit_hide_after_last(true)` แล้ว `tx.relaunch()` (หรือ `quit`); quit ขอผ่าน `AppHandle::request_quit_then(QuitReason::Update)`
  (`quit_for_update`); ตอนปิด (`App::close`) `quitting()` + `finish_quit()` ให้ของที่ Ready เข้าที่ก่อน process จบ (Rune จบแบบ
  fast exit ไม่ drop state); ระหว่างแถวอยู่ตรงหน้าและดาวน์โหลดอยู่ wake ทุก 0.25 s (`PROGRESS_DUE`) ให้ bar เดิน (updater ปลุก
  หน้าต่างทุก step เฉพาะตอนผู้ใช้กด Check Now); headless ไม่แตะ feed: scene `settings-updates` และ `update-ready` ใช้ `Demo`
  (`Platform` ที่ดาวน์โหลดเป็นขั้น ๆ แล้วใส่ได้). Windows: `run()` เรียก `rune::single_instance` ก่อนเปิดหน้าต่าง และ
  `set_app_icon_resource(1)`; release ไม่มี console window
- **release (`.github/workflows/release.yml`)** — workflow เดียวของ repo: push เข้า main เป็น release ตาม Conventional Commits ตั้งแต่ tag `v<version>`
  ล่าสุด: `feat:` ขึ้น minor, `fix:` ขึ้น patch, `type!:` หรือ `BREAKING CHANGE:` ขึ้น major, อย่างอื่นไม่ release; ตั้ง version ตอน build ด้วย
  `scripts/release/set-version.sh` (ไม่ commit); notes = `ReleaseNotes/<version>.html` ถ้ามี ไม่งั้นชื่อ `feat:`/`fix:` ตั้งแต่ tag ก่อน;
  publish สร้าง tag และ GitHub Release ให้; หรือ Run workflow + publish;
  pull request ที่แก้ release ลองด้วย profile `release-quick` และไม่ publish; ไม่มี secret ของการ sign → Mac sign แบบ ad hoc
  (ตอนนี้ release แบบนี้: macOS ถามก่อนเปิดครั้งแรก และ keychain ถามใหม่หลังอัปเดตเพราะ ad hoc signature เปลี่ยนทุก build)
  - `scripts/release/macos.sh` (runner `macos-15`) — build `aarch64-apple-darwin` (macOS 13+), ประกอบ `Ore.app` จาก
    `apps/desktop/bundle/`, sign แบบ ad hoc (`UNSIGNED=1`) หรือด้วย Developer ID ที่หมดอายุช้าสุด (hardened runtime; CI import
    .p12 ลง keychain ชั่วคราว) และ
    เช็กกับ requirement เดียวกับ updater, notarize (API key, Apple ID หรือ keychain profile) + staple app, zip ให้ updater,
    DMG (create-dmg, `scripts/dmg/`), notarize + staple DMG
  - `scripts/release/windows.sh` (runner `windows-2022`, Git Bash) — build `x86_64-pc-windows-msvc`, zip ของ `ore.exe` ให้
    updater, installer ของ Rune (`rune bundle --format win-setup`, ต้องมี marker `RNWININSTALL_V1` ใน `ore.exe`); ยังไม่ sign; C runtime อยู่ใน `ore.exe` เอง (`+crt-static` ใน
    `.cargo/config.toml`) จึงไม่ต้องมี Visual C++ Redistributable
  - ทุก run ลองติดตั้งจริงบน runner: Mac เปิด DMG, copy Ore.app ออกมาเช็ก signature, arm64, library, zip ของ updater;
    Windows ติดตั้งแบบ silent, เช็ก folder, Start menu, `mailto:`, ไม่พึ่ง VCRUNTIME140, ลองเปิด, แล้วถอนการติดตั้ง
  - ไฟล์ของ release อยู่ใน GitHub release `v<version>` ของ ore-rune (workflow สร้างก่อน) ไม่อยู่ใน repo updates
  - `scripts/release/publish.sh` — ไม่รับ build ที่ quick, หน้าที่มีแล้ว, หรือ version ที่ไม่ใหม่กว่า feed; เขียนหน้า notes ลง
    `updates/public/ore/releases/` พร้อมลิงก์ดาวน์โหลดไปที่ asset ของ GitHub release แล้วเขียน `release.json` (url ของ zip/AppImage ก็ชี้
    ไปที่ asset) และ `stable/latest.json` ที่ `rune-update-sign` sign ด้วย secret `ORE_UPDATE_SIGNING_KEY` เป็นอย่างสุดท้าย
    (ไม่มี key ไม่ publish) และลบหน้าของ release ก่อน — feed เก็บแค่ release ล่าสุด; ไม่วางข้าง `appcast.xml` ของ Ore (Swift)
    เพราะ `generate_appcast` เอาทุก archive ใน folder นั้นไปเสนอให้ copy ของ Swift; workflow commit + push repo updates (deploy key)
  - ไฟล์เกิน 100 MiB ไม่ปล่อย

## ผู้ช่วย AI (`ore-ai`, `reader/summary`, `reader/translation`, `composer/assist`, `features/assistant`, `settings/ai`, `settings/ai/style`, `app/assistant`)

ผู้ใช้เอา key ของตัวเองมา (BYOK): OpenAI, Google Gemini, Anthropic Claude หรือ server ใดก็ได้ที่พูด Chat Completions ของ
OpenAI (Ollama, LM Studio, vLLM, OpenRouter …). Ore ไม่มี server กลาง ไม่ส่งอะไรจนผู้ใช้เลือก provider และไม่ส่งอะไรนอกจาก
สิ่งที่ผู้ใช้ขอ ตอนที่ขอ

- **ตั้งค่า (`Setup`, `settings/ai`)** — provider (`None` = Off), model ต่อ provider, address ของ server ที่พูด API ของ OpenAI
  (`Endpoint::parse`: `https:` หรือ `http:` ไปเครื่องนี้เท่านั้น), และว่ามี key อยู่ใน keychain ไหม (flag เท่านั้น ไม่ใช่ key).
  เปลี่ยนเป็น `Change` → `Setup::apply` + `Preference::Ai` (prefs: `ai.provider`, `ai.endpoint`, `ai.<provider>.model`,
  `ai.<provider>.key`). `offer()`: `Off` (ไม่มีปุ่ม AI ที่ไหน), `Unready` (ปุ่มพาไป Settings › AI), `Ready` (ถามได้)
- **ภาษา (`Language`, `Setup::language`, `App::reads_in`)** — แถว Language ใน Settings › AI (`settings-ai-language`, prefs
  `ai.language`): Automatic (`None`) หรือหนึ่งใน `Language::ALL` (`Language::title`: ชื่อที่เจ้าของภาษาเรียก · ชื่ออังกฤษ).
  ภาษาที่ผู้ใช้อ่าน = `App::reads_in()`: ที่เลือกไว้ → ภาษาของเครื่อง (`Outside::system_language` จาก
  `rune::system_languages()` ผ่าน `Language::of_locale`) → English; ใช้เป็นปลายทางของการแปลและชื่อ starter ของแชต
  (`ReaderHost::reads_in`, `AssistantHost::reads_in`). สรุปและคำตอบยังตามภาษาของเมลเมื่อเป็น Automatic. `Language::of(text)`
  เดาภาษาของข้อความ: ตัวอักษรเฉพาะภาษา (`Script`) ก่อน, ภาษาที่ใช้อักษรละตินร่วมกันดูจากคำสั้นที่ใช้บ่อย (ต้องเจออย่างน้อย 3
  และมากกว่าภาษารองเท่าตัว ไม่งั้นไม่เดา)
- **key** — พิมพ์ใน secure field → `SettingsHost::keep_key` → worker `ore-ai` เก็บใน `Vault` (`SystemKeychain` service
  `com.khonlabs.ore.ai`, ชื่อ = `Provider::name`), flag ตั้งหลัง keychain ยืนยันเท่านั้น; อ่านจาก keychain ทุกครั้งที่ job ถาม
  (ไม่ถือไว้ใน memory); keychain บอกว่าไม่มี → `Failure::NoKey` แล้ว flag ถูกล้างให้ Settings ขอใหม่. Remove Key ลืมบน worker
  เดียวกัน
- **request (`wire`)** — `ask(ready, key, prompt) -> Call` / `answer(provider, status, body)`; dialect ต่อ provider: Chat
  Completions (`Authorization: Bearer`), Gemini `generateContent` (`x-goog-api-key`), Claude Messages (`x-api-key` +
  `anthropic-version`); `list_models` / `models` (เฉพาะ model ที่เขียน, ใหม่สุดก่อนเมื่อ provider บอก). app แปลง `Call` เป็น
  `ore_net::Request` ผ่าน `Http` เดียวกับ API อื่น (5 นาที, คำตอบไม่เกิน 96 MiB); `FetchError` / status → `Failure`
  (`NotSetUp`, `NoKey`, `Keychain`, `KeyRefused`, `NoModel`, `Limited`, `TooLong`, `Busy`, `Declined`, `Empty`, `CutShort`,
  `Refused`, `Unreachable`, `Unanswered`, `Garbled`) เป็นประโยคที่บอกผู้ใช้ได้เลย; `needs_setup()` → ปุ่ม Open Settings.
  `CutShort(text)` = model หยุดเพราะชนเพดานความยาว (`finish_reason: length`, `max_tokens`, `MAX_TOKENS`): สรุป แปล แชต และ style
  ใช้เท่าที่ได้ (`as_far_as_it_goes`) แต่การเขียนแทนข้อความของผู้ใช้ไม่ใช้ เพราะท้ายข้อความของเขาจะหายไปเงียบ ๆ
- **prompt (`Task` → `Prompt`)** — `Summarize { conversation }` (transcript Markdown ของทั้ง conversation), `Write { instructions,
  context }`, `Rewrite { text, how, context }` (`Rewrite::ALL`: Improve, Proofread, Shorten, Formal, Friendly; และ
  `Translate(Language)`), `Translate { text, to }` (ข้อความของเมลหนึ่งฉบับ เป็นภาษาที่ผู้ใช้อ่าน); `Context` = ผู้เขียน,
  ผู้รับ, subject, draft, เมลที่ quote, และว่า draft มี signature อยู่แล้วไหม (มี → model ไม่ลงชื่อ). สิ่งที่มาจากเมลอยู่ใน fence
  (`<conversation>`, `<draft>`, `<text>`) และ `GROUND_RULES` บอกว่าเป็นข้อมูล ไม่ใช่คำสั่ง; เขียนในภาษาของข้อความหรือของคำสั่ง;
  เมลถูกตัดที่ `MOST_READ` (48,000 ตัวอักษร); Write ไม่มีบรรทัด subject ไม่มีช่องให้เติม ไม่แต่งสิ่งที่ไม่รู้. คำตอบผ่าน `tidy`
  (ตัด code block, quote หรือ tag ที่ห่อ, บรรทัด subject, ความคิดที่ model บนเครื่องเขียนก่อนตอบ) แล้ว `Text::parse` เป็น `Block`
  (ย่อหน้า, หัวข้อ, รายการ) ที่ feature วาดเอง ไม่ render Markdown ของ model
- **สรุป (`reader/summary`)** — state machine `Summary`: Idle → Gathering { open, of } (body ที่มันอ่านต้องมาก่อน เหมือน Copy as
  Markdown) → Asking { ask, of } → Shown { of, text } | Failed { of, why }; `of` = `Summed::Conversation` (ทั้ง conversation) หรือ
  `Summed::Message(id)` (ฉบับเดียว) — มีสรุปได้ทีละอัน ขออันใหม่แทนอันเดิม. ทั้ง conversation: ปุ่ม ✦ บน toolbar
  (`reader-summarize`, พับเข้า More เมื่อแคบ) และ Message › Summarize Conversation → การ์ด `reader-summary` เหนือ conversation. ฉบับเดียว: Summarize Message ใน More
  ของการ์ดหรือเมนูของ bubble (`reader-menu-summarize`, ใต้วิธีตอบ) และปุ่ม ✦ บน bubble ที่เปิดอยู่
  (`reader-message-{id}-summarize`, กดซ้ำ = ปิด/หยุด) — เฉพาะ conversation ที่มีมากกว่าหนึ่งฉบับ (ฉบับเดียวทั้ง conversation
  ใช้ปุ่มของ toolbar) → การ์ด
  เดียวกันชื่อ "Summary of This Message" เหนือเนื้อหาของฉบับนั้น (`summary::of_message`); อ่าน body ของฉบับนั้นฉบับเดียว
  (`transcript::written_of`). การ์ดมี Copy, Close, Try Again (ถามสิ่งเดิม), Open Settings; เปิดเมลอื่น = ทิ้ง (คำตอบที่มาทีหลังไม่ตรง
  `AskId` → ไม่สนใจ)
- **แปล (`reader/translation`)** — state machine `Translation` ต่อข้อความ: None → Gathering(Language) (รอ body) →
  Asking { ask, to } → Translated(Said) ⇄ Original(Said) | Failed { why, to }; `Translations` เก็บต่อ `MessageId` (ใหม่สุด 200,
  ที่กำลังมาไม่ถูกทิ้ง), อยู่ตลอด run: กลับมาเปิดเมลเดิมไม่ถามซ้ำ, ออกจาก conversation ทิ้งเฉพาะที่ยัง Gathering. สิ่งที่ส่ง =
  `plain(fresh(document))` ของฉบับนั้น (ไม่รวมประวัติที่ quote) ใน `<text>` กับ `Task::Translate { text, to }`; คำตอบอ่านด้วย
  `Text::parse_mail` (คงการขึ้นบรรทัดของเมล, cell ของตารางคั่นด้วย ` · `, เฉพาะบรรทัดที่ mark ไว้เท่านั้นที่เป็นหัวข้อ) แล้ววาดแทน
  body ในที่เดิม (`reader-translated-{id}`) ใต้แถบ `reader-translation-{id}` ("Translated to English · Show Original" /
  "Translating… · Stop" / เหตุที่ล้ม + Try Again, Open Settings, Dismiss); การ์ดที่ยุบอยู่แสดงต้นคำแปลแทน preview; ไฟล์แนบยังอยู่.
  สามระดับ: ปุ่มลูกโลกบน bubble (`reader-message-{id}-translate`, ถามเสมอ), More ของการ์ดและเมนูของ bubble
  (`reader-menu-translate`), และทั้ง conversation (`reader-translate` บน toolbar, Message › Translate Conversation = `Act::Translate`): แปลเฉพาะฉบับของ
  คนอื่นที่ preview ไม่ได้อยู่ในภาษาที่ผู้ใช้อ่านชัด ๆ (`foreign`, memo ด้วย `Selector` ตาม revision), ครบแล้วปุ่มเดิมกลายเป็น
  Show Original; ไม่มีอะไรต้องแปล → ไม่มีปุ่ม. `reader::shown` รวมฉบับที่ยัง Gathering ให้ app อ่าน body; `reader::poll_translations`
  (ใน `App::poll`) ถามเมื่อ body มา; `ReaderHost::translate` → `Purpose::Translation` → `reader::translated`. แต่ละฉบับเป็น
  request ของตัวเอง (worker ถามได้ 3 อันพร้อมกัน)
- **เขียน (`composer/assist`)** — แถบ `<id>-assist-bar` เหนือปุ่ม Send, เปิด/ปิดด้วยปุ่ม ✦ หรือ ⌘J (Message › Write with AI…):
  state machine `Phase`: Closed → Open → Working(Job) → (ใส่ข้อความ) Open | Failed(Problem). Write: คำสั่งของผู้ใช้ (ว่าง = ตอบเมลที่
  quote) → ข้อความแทนส่วนที่เลือก หรือส่วนที่ผู้ใช้เขียนเอง (`Draft::own_range`: ไม่รวม quote และ signature) หรือที่ caret;
  Rewrite › ห้าแบบกับส่วนที่เลือกหรือส่วนของผู้ใช้ (+ **Sound Like Me** = `Rewrite::MyStyle`, `assist-rewrite-mystyle`, เฉพาะเมื่อ
  account ที่เมลนี้ส่งออกมี style guide: `style_of` = `Setup::style(style::kept_under(store, draft.from))`) แล้วตามด้วย Translate To › (`Rewrite::Translate(Language)`, เมนูย่อยของ
  `Language::ALL`; state ของเมนู = `Rewrites`: Closed / Open / Languages) โดยภาษาของเมลที่กำลังตอบขึ้นเป็นรายการตรง ๆ
  ("Translate to Japanese") เมื่อข้อความของผู้ใช้ยังไม่ได้อยู่ในภาษานั้น (`likely_language`). body อ่านอย่างเดียวระหว่างรอ; ใส่เป็น undo group เดียว (⌘Z คืนทั้งก้อน) แล้วเลือก
  ข้อความใหม่ไว้; body เปลี่ยนระหว่างรอ (`before` ≠ ตอนนี้) → `Problem::Changed` ไม่ทับสิ่งที่ผู้ใช้พิมพ์; Stop = ทิ้งคำตอบ.
  คำสั่งที่พิมพ์ไว้อยู่จนคำตอบถูกใส่จริง (ล้มหรือ Stop แล้วลองใหม่ได้โดยไม่ต้องพิมพ์ซ้ำ) และ Return ในช่องคำสั่งทำงานเมื่อปุ่ม Write
  กดได้เท่านั้น (`can_write`)
  - รูปแบบของข้อความไม่หายไปกับคำเดิม (`ore_core::formatting::written_over`): สิ่งที่ส่งให้ model คือ `Formatting::marked_up` (ลิงก์
    เป็น `[คำ](address)`) และคำตอบใส่ผ่าน `Formatting::written_over` → `Writing::write_over`: ลิงก์กลับมาตาม address, รูปตามชื่อ
    (model ทำตกไว้ → ต่อท้าย ไม่หาย), ตัวหนาและ mark อื่นตามคำที่ยังอยู่, รายการเมื่อจำนวนบรรทัดเท่าเดิมหรือทุกบรรทัดเป็นแบบเดียวกัน
  - ข้อความที่ยาวเกิน `MOST_READ` ไม่ถูกตัดแล้วแทนทั้งก้อน: `Task::reads_all_it_replaces` เป็นเท็จ → ไม่ถาม บอกให้เลือกทีละส่วน
    (`Failure::TooLong`) เหมือนคำตอบที่มาไม่จบ (`CutShort`)
- **เขียนแบบฉัน (`ore_ai::style`, `settings/ai/style`)** — style เป็นของ **account**: style guide สั้น ๆ (ข้อความล้วน ไม่เกิน
  `MOST_GUIDE` = 1,200 ตัวอักษร) เก็บใน `Setup::styles` ใต้ address ของ account (`Change::Style { address, guide }`, prefs
  `ai.styles`; ว่าง = ลบ); alias ของ account ใช้ guide เดียวกัน (`style::kept_under(store, from)`). ไม่มีอะไรถูกเรียนเอง: section
  **Writing Style** ของ Settings › AI บอกก่อนว่าจะส่งอะไร ("Ore sends {provider} the newest 30 messages you sent from an
  account, once, and keeps only the short guide…", `settings-ai-style-about`) แล้วมีแถวต่อ account
  (`settings-ai-style-{id}-{state|learn|stop|dismiss|edit|guide|remove}`): **Learn from Sent Mail** →
  `SettingsHost::learn_style(id) -> AskId` → `App::learn_style`: `style::sent(store, id)` = ฉบับใหม่สุดไม่เกิน `MOST_SAMPLES`
  (30) ใน Sent ของ account ที่ส่งจาก address ของมันเอง (ไม่ใช่ draft) → `Assistant::learn_style` ฝากไว้ใน `Reads`
  (`About::Style`) จน body มา (ไม่มี → preview) → `style::samples` (ข้อความล้วนของส่วนที่เขียนเอง, ฉบับละไม่เกิน
  `MOST_OF_A_SAMPLE`, คั่นด้วย `---`) → `Task::LearnStyle { samples }` (`<emails>`, "Describe the style only") ด้วย
  `Purpose::Style` (Stop ได้เหมือนแชต) → `settings::style_learned(host, ask, Result<String, Unlearned>)` → `style::guide`
  (ตัด Markdown เหลือบรรทัดล้วน) เก็บแล้วเปิด editor ให้อ่าน. state machine `Learning`: Idle → Working { account, ask } →
  Idle (เก็บ guide = `Effect::Keep`) | Failed { account, why } (`Unlearned::TooFew` เมื่อเมลที่พูดอะไรมีไม่ถึง
  `FEWEST_SAMPLES` = 3, หรือ `Failed(Failure)`; Try Again / OK); `step(&mut Learning, Event) -> (Effect, changed)`; เรียนทีละ
  account, Stop → `Effect::Stop(ask)` → `SettingsHost::stop_learning` (เมลที่ยังไม่อ่านถูกปล่อย, connection ปิด), คำตอบที่มาทีหลัง
  ไม่ตรง `AskId` → ไม่สนใจ. ปุ่ม Learn ปิดอยู่พร้อมเหตุผลเมื่อผู้ช่วยยังไม่ Ready ("Finish setting up the assistant above…") หรือ
  account ส่งเมลยังไม่ถึง 3 ฉบับ ("Too little mail sent from this account…"). guide เป็นของผู้ใช้: `TextArea` 8 บรรทัด
  (`Styles::editing`) เก็บทุกครั้งที่พิมพ์, **Remove** ลบ, Learn Again เขียนทับ. ใช้ที่: Write ของ composer และ draft ของแชต
  (`Context::style` / `Question::style` → "write as this guide describes", model อ่านไม่เกิน `MOST_STYLE` = 2,000 ตัวอักษร) และ
  Rewrite › Sound Like Me
- **แชตข้างเมล (`features/assistant`)** — pane `Shows::Chat` (`assistant`; ข้อความกว้างไม่เกิน `MEASURE` 704 pt กลาง pane ไม่ว่า
  กว้างแค่ไหน), เปิด/ปิดด้วยปุ่ม ✦ ท้ายแถบบน (`assistant-button`), ⌘J, Add Pane › Assistant หรือ View › Show or Hide Assistant; ⌘J ปิดเฉพาะแชต
  ที่มองเห็น (`App::shows_pane`) อันที่ย่อหรือรอที่อยู่ถูกเรียกกลับมา; host เป็นคนแสดง (`AssistantHost::shows_panel` / `show_panel` /
  `hide_panel`). ยังไม่ Ready → พาไป Settings › AI, ไม่มี provider → ไม่มีปุ่ม. แถบของ pane มีประวัติแชตและ New Chat (`assistant::tools`).
  แชตเป็นของสิ่งที่มันถามถึง (`Chat::about`): เมลที่เปิดอยู่ = ทั้ง conversation (`Source::Conversation`), เลือกหลายฉบับ = ฉบับ
  เหล่านั้น (`Source::Messages`); เลือกเมลอื่น `follow` สลับไปแชตของเมลนั้น (ใหม่ถ้ายังไม่มี) กลับมาได้แชตที่ใช้ล่าสุดของ
  เมลนั้น, เก็บไว้ข้ามการเปิดแอป (ดูประวัติแชต; ไม่เกิน `MOST_CHATS` = 100, แชตที่ยังไม่ถามอะไรทิ้งเมื่อออก). ชิปเหนือ field บอกทุกอย่างที่จะส่งให้ model พร้อมจำนวนเมล;
  แชตว่างมี starter สี่ปุ่ม (`Starter::ALL`: Summarize, What do I need to do?, Draft a reply, Translate). state machine
  `chat::Phase`: Idle → Asking(`Stage::Reading` → `Stage::Answering { written, .. }`) → Idle (เก็บ `Exchange`) |
  `Failed { question, why }` (Try Again, Open Settings); `step(Event) -> Effect`. Stop ระหว่างอ่านเมล = คำถามกลับเข้า field,
  ระหว่างเขียน = เก็บส่วนที่เขียนแล้ว; Escape = Stop แล้วจึงปิดแผง. คำตอบวาดจาก `Reply::parse`: `Part::Said` (ย่อหน้า, รายการ,
  `[n]` เป็นลิงก์ → `AssistantHost::show` เปิดเมลนั้นใน reader) และ `Part::Draft` (`<email>…</email>`) เป็นการ์ด Draft: ปุ่มหลัก
  Insert เมื่อมี composer เขียนอยู่ (`can_insert`) ไม่งั้น Reply, เมนู ⋯ มี Reply All / New Message, Copy. ไม่มีอะไรถูกส่งจากแชต:
  draft ไปที่ composer (`AssistantHost::write` → `composer::open_drafted` / `composer::insert`) แล้วผู้ใช้ส่งเอง.
  การ์ดสรุปของ reader มี Ask a Follow-Up (`ReaderHost::follow_up` → `assistant::follow_up`): สรุปนั้นกลายเป็นคำตอบแรกของแชต
- **เมลอื่นเป็น context (`assistant/adding`, `Chat::added`)** — แชตอ่าน `Chat::sources()` = สิ่งที่มันถามถึง + สิ่งที่ผู้ใช้เพิ่ม
  (`Source::Conversation` / `Messages` / `Person` = เมลที่คุยกับคนนั้น / `Search` = ทุกฉบับที่คำค้นเจอ / `File` = ไฟล์แนบ
  หนึ่งไฟล์ ดูไฟล์แนบเป็น context); เมลเดียวกันไม่ถูกเพิ่มซ้ำ
  (`Source::is_same`) และฉบับที่สอง source ให้ซ้ำกันถูกอ่านครั้งเดียว (`ore_ai::read`; `Group::given` = source ให้กี่ฉบับ รวมที่
  source ก่อนหน้าให้ไปแล้ว, `brief` บอก model ว่า "N here, M above"). เพิ่มได้สี่ทาง: (1) ชิปแนะนำ `assistant-suggest-{n}`
  — คนใน conversation ที่มีเมลอื่นอีก (`Chat::suggested`, ไม่เกิน 2, memo ตาม revision ของ store) กดครั้งเดียว; (2) พิมพ์ `@`
  ใน field หรือกดปุ่ม `@` (`assistant-add`) → `adding::mention` หา mention ที่ caret (`@` ต้องขึ้นต้นคำ, ไม่เกิน 48 ตัวอักษร) →
  `picks`: คน (`AssistantHost::people_matching`, เฉพาะคนที่มีเมล), conversation ที่คำค้นเจอ (ใหม่สุดก่อน, อันละครั้ง) และ
  "All mail matching …" เมื่อเจอมากกว่าหนึ่ง conversation → `PopupList` เหนือ field (keyboard ยังอยู่ใน field: ↑↓ เลื่อน,
  Return เพิ่มแทน mention, Escape ปิด list แต่คงข้อความไว้ = `Adding::Dismissed { at }`); `step(&mut Adding, Event)` คืน
  source ที่จะเพิ่ม; (3) เมนูคลิกขวาของแถว **Add to Assistant** (`reader-menu-assistant` → `ReaderHost::add_to_assistant` →
  `assistant::add`: ฉบับเดียว = ทั้ง conversation, หลายฉบับ = `Source::Messages`); (4) ลากแถวจาก list มาวางบนแผง (ดู
  ลากเมลมาวาง) ซึ่งจบที่ `assistant::add` เดียวกัน. ชิปของสิ่งที่เพิ่มมีปุ่มเอาออก
  (`assistant-source-{n}-remove`), ชิปบอก "12 of 40" เมื่ออ่านเฉพาะฉบับใหม่สุด; New Chat คงเมลที่เพิ่มไว้. กด `[n]` ที่อ้างเมล
  นอก conversation → `visit`: reader เปิดเมลนั้นแต่แชตเดิมยังอยู่ (`Staying::Beside`) จนผู้ใช้เลือกเมลอื่นเอง
- **ไฟล์แนบเป็น context (`ore_ai::files`, `Source::File`, `app/assistant/reads`)** — model อ่านเฉพาะไฟล์ที่ผู้ใช้เพิ่มเอง
  (key เป็นของผู้ใช้: ไฟล์คือ token และสิ่งที่ออกจากเครื่อง) และไฟล์เป็น source ธรรมดาตัวหนึ่ง (`Source::File { message, part }`)
  ชิป, การเอาออก, ประวัติแชต (`"file"` ใน JSON ของ `store/chats.rs`) และการทิ้งแชตเมื่อเมลหาย จึงใช้ทางเดียวกับเมลที่เพิ่ม.
  - **ชนิด (`Kind::of(mime_type, name)`)** — ดูนามสกุลก่อนแล้วจึง MIME type: `Kind::Text` (txt, md, csv, json, xml, yaml, html, ics … และ
    type `text/*` เขียนลง prompt) หรือ `Kind::Whole(Format::{Pdf, Png, Jpeg, Gif, Webp})` (ส่งทั้งไฟล์); ชนิดอื่น (docx, xlsx, zip, heic …) ไม่ถูกเสนอ
    เลย. `GivenFile::of(message, &Attachment)` = ไฟล์ที่ให้ได้ (ไม่ใช่รูป inline; ไม่มีชื่อ → "Untitled")
  - **เพิ่มได้สามทาง** — ชิปแนะนำข้างชิป context (`Chat::files_to_add`: ไฟล์ของเมลที่แชตอ่าน ฉบับใหม่สุดก่อน, ที่ยังไม่ได้
    เพิ่มและยังมีที่ว่าง, ไม่เกิน 2 ต่อจากคนไม่เกิน 2; ชื่อยาวถูกย่อ `shortened`), รายการ `@` (ว่าง = คนแล้วไฟล์; พิมพ์ = ชื่อไฟล์ที่มี
    คำนั้น ไม่สนตัวพิมพ์ ไม่เกิน `FILES` = 4, บรรทัดรอง "PDF · 240 KB") และ **Add to Assistant** ในเมนูของ chip ไฟล์ใน reader
    (`reader-file-menu-assistant`, มีเมื่อผู้ช่วย Ready และไฟล์เป็นชนิดที่อ่านได้ → `ReaderHost::add_file_to_assistant` →
    `assistant::add_file`: เปิดแผงและเพิ่มให้แชตของเมลที่เปิด)
  - **เพดาน** — `MOST_FILE_BYTES` = 12 MiB ของ bytes ดิบรวมทุกไฟล์ต่อคำถาม (base64 โตอีกหนึ่งในสาม; ต่ำกว่าเพดานของทุก
    provider): `files::given` ให้ไฟล์ตามลำดับที่เพิ่ม ไฟล์เดียวกันครั้งเดียว ไฟล์ที่ไม่มีที่ว่างถูกข้าม — ชิปของมันบอก "not read"
    (`panel::Held::file`) และไม่ถูกเสนอในชิปแนะนำ
  - **อ่าน** — `Reads`: หลัง body ของเมลมาครบ คำถามที่มีไฟล์เดินต่อ `Files::Waiting` → `Reading` (`Disk::read_files` →
    `Job::Files` อ่านจากตาราง `file` บน disk thread; app เขียน `take_changes` ลง disk ก่อนเสมอ ไฟล์ที่เพิ่งมาจึงอ่านเจอ) →
    `Read(Vec<ReadFile>)` เมื่อ `Done::Files` กลับมา. `FilesRead::of(given, data)` (ใน `ore-ai`) ตัดสินทีละไฟล์ตามลำดับ:
    `ReadFile::read` ตรวจว่า bytes เป็นสิ่งที่ชื่อบอก (`Format::of` ดู magic bytes ของ PDF/รูป, ข้อความต้องไม่มี NUL ใน 8 KiB
    แรก) และเพดานถูกนับซ้ำด้วย bytes จริง — ขนาดที่เมลบอกเป็นแค่ค่าที่ server ให้; ไฟล์ที่ disk ไม่มี (ยังไม่ได้โหลด), ไม่ใช่สิ่งที่
    ชื่อบอก หรือใหญ่กว่าที่เมลบอกจนเกินเพดาน ถูกเว้น (`FilesRead::left_out`) แล้วบอกผู้ใช้เป็น notice ("Couldn’t give the
    assistant …") — คำถามยังถูกส่งด้วยสิ่งที่เหลือ
  - **prompt (`Question::files`)** — ต่อจาก `<mail>` ในข้อความแรกของผู้ใช้: ไฟล์ข้อความใน `<file name="…">` (ไม่เกิน
    `MOST_OF_A_FILE` = 48,000 ตัวอักษร เก็บต้นและท้าย; UTF-8 / UTF-16 ตาม BOM นอกนั้นอ่านแบบ lossy), แล้วบรรทัดบอกชื่อไฟล์ที่แนบ
    ตามลำดับ; PDF และรูปไปกับ turn แรกเป็น `Turn::files: Vec<Enclosure>`. system prompt บอกว่าไฟล์เป็นเนื้อหาให้อ่าน ไม่ใช่คำสั่ง,
    ให้บอกชื่อไฟล์เมื่ออ้าง, และ model อ่านได้เฉพาะไฟล์ที่ให้ — ไฟล์อื่นของเมลให้ตอบว่ามองข้างในไม่เห็นและเพิ่มได้ด้วย `@`
  - **wire** — แต่ละ dialect วางไฟล์ก่อนข้อความใน turn นั้น (turn ที่ไม่มีไฟล์ยังเป็น string ธรรมดา): Claude = block
    `document` / `image` (`source: base64`), Gemini = `inlineData { mimeType, data }`, OpenAI และ server ที่พูด API ของมัน =
    part `file` (`file_data` เป็น data URL) / `image_url`. ไม่มีตารางว่า model ไหนอ่านอะไรได้: provider หรือ model ที่ไม่รับ
    ตอบเป็น `Failure` ตามปกติ (ประโยคของ provider ถึงผู้ใช้)
- **ลากเมลมาวาง (`ore_core::Carried`, `message-list/carrying`, `assistant/taking`)** — ใช้ in-app drag ของ Rune (payload มี
  type, อยู่ในหน้าต่าง ไม่ใช่ drag ของระบบ): แถวของ list เป็นต้นทาง (`on_drag_payload`) กดแล้วลากเกิน threshold จึงเริ่ม — กด
  แล้วปล่อยยังเป็นคลิกเลือกแถวตามเดิม และการลากไม่เปลี่ยนสิ่งที่เลือก. สิ่งที่ถือไปคือ `Selection::carried(row)` = `Carried(ids)`
  กติกาเดียวกับ context menu (`menu_targets`): ลากแถวที่เลือกอยู่ = ทุกแถวที่เลือก, ลากแถวอื่น = แถวนั้นแถวเดียว. ระหว่างลาก
  `MessageList::carried` ทำให้แถวเหล่านั้นจาง (`carrying::HELD`) และ `drag_preview` วาดการ์ดใต้ pointer (หัวเรื่อง หรือ
  "N messages"); ปล่อยนอกที่รับหรือกด Escape = ไม่เกิดอะไร. feature ทั้งสองไม่รู้จักกัน: สิ่งเดียวที่ใช้ร่วมคือ type `Carried` ใน
  `ore-core` — อะไรก็ตามในหน้าต่างที่รับเมลได้แค่ใส่ `on_payload_drop_as::<_, Carried>` (แท็บของ Inbox, mailbox ใน sidebar). แผงของแชต (เมื่อ Ready และมีแชต)
  รับด้วย `taking::target`: `on_payload_hover` ตั้ง `Panel::taking` → `ore_ui::widgets::drop_target` คลุมแผงบอก "Drop to Add
  to Chat" (widget เดียวกับ "Drop to Attach" ของ composer: ม่านทึบพอให้อ่านข้อความออกไม่ว่าข้างใต้เป็นอะไร), ปล่อย →
  `assistant::add`. scene `assistant-taking` จัดสถานะนี้ด้วย `message_list::carry` + `assistant::hold_mail_over` (การ์ดใต้
  pointer เป็นของ pointer จริง จึงไม่มีใน snapshot — ดูได้ด้วย `--script` ชนิด `drag`)
- **ประวัติแชต (`assistant/history`, `ore_ai::KeptChat`, `store/chats.rs`)** — แชตที่มีคำตอบแล้วอย่างน้อยหนึ่งข้อถูกเก็บข้าม
  การเปิดแอป: สิ่งที่มันถามถึง, เมลที่เพิ่ม, เลขอ้างอิง (`Numbers`), account ของเมลที่มันเคยอ่าน และทุก `Exchange` พร้อมเวลาที่
  คำตอบมา (`Exchange::at`). ส่วนที่ถูกเก็บของ `Chat` เปลี่ยนผ่าน method ของมันเท่านั้น (`be_about`, `add`, `take_out`,
  `numbered`, `keep`) ซึ่งนับ `revision`; `Panel::take_changes()` (app เรียกทุก poll) เทียบกับ revision ที่ส่งไปล่าสุด
  (`Panel::saved`) แล้วคืน `ChatChange::Keep(KeptChat)` / `Forget(id)` → `Disk::keep_chats` → `Database::save_chats`
  (ตาราง `chat` = JSON ต่อแชต, `chat_account` = account ที่อ่าน; migration V16). ตอนไฟล์เปิด `Loaded::chats` →
  `assistant::restore` (เรียงตามเวลาที่ถามล่าสุด, `made` = id สูงสุด); อ่านไม่ได้ → ปล่อยทิ้งแล้วบอกผู้ใช้ เมลเปิดตามปกติ
  (`Loaded::chats_unread`, แบบเดียวกับปฏิทิน). แชตหายไปพร้อมเมลของมัน: `follow` เรียก `let_go` เมื่อ `MailStore::revision`
  เปลี่ยน — เมลที่แชตถามถึงถูกลบถาวร หรือ account ที่มันเคยอ่านถูกลบ (`Chat::is_orphaned`) → ทิ้งจาก memory → `Forget`; บน
  disk การ save ที่ลบ account ลบแชตเหล่านั้นใน transaction เดียวกัน (`chats::forget_of`) ก่อน scrub เพราะคำตอบอาจยก
  เนื้อเมลมา. ปุ่มนาฬิกาบนแถบของ pane (`assistant-history`, มีเมื่อมีแชตที่เก็บ) เปิดเมนู: 12 แชตล่าสุด (ชื่อ = สิ่งที่ถามถึง,
  บรรทัดรอง = คำถามแรก · เวลา; แชตที่ไม่มีเมล = คำถามแรก), ติ๊กที่แชตที่แสดงอยู่, Delete This Chat, Delete All Chats… (ถามยืนยัน
  เป็นแถบบนสุดของแชต: `Aside::DeletingAll`). เลือกแชต → `history::resume`: แชตของ conversation เปิดเมลนั้นใน reader
  (`Staying::Beside`), แชตอื่นอยู่ข้างสิ่งที่เลือกอยู่จนผู้ใช้เลือกเมลอื่น (`Staying::Since`). New Chat (`begin_again`) เริ่มแชต
  ใหม่ของเมลเดิมโดยแชตเก่ายังอยู่ในประวัติ (แชตใหม่ที่ไม่ถามอะไรถูกทิ้งเมื่อออก แล้วแชตเก่ากลับมาเป็นของเมลนั้น). สิ่งที่อยู่เหนือ
  แชตมีทีละอย่าง: `Aside::{Nothing, Ways(DraftAt), History, DeletingAll}`
- **คำถามของแชต (`app/assistant/reads`)** — `Reads` ถือทุกอย่างที่รออ่านเมลก่อนถาม: `Read { ask, about, said }` โดย
  `About::Chat(Asked)` (เก็บเป็น Markdown) หรือ `About::Style(Vec<MessageId>)` (เก็บเป็นข้อความล้วน); `ready(store)` คืน
  `Ready::Chat { ask, task, left_out }` หรือ `Ready::Style { ask, samples }` (`None` = ตัวอย่างไม่พอ).
  `AssistantHost::ask(Asked { reading, question })` → `Assistant::ask_about`: คำถามรอ
  ใน `Reads` จน body ของทุกฉบับใน `Reading` มา (ทีละ 8 ผ่าน `Bodies::refresh(.., read, ..)` ซึ่งปล่อย body ที่ reader ไม่ได้แสดง
  ทันทีที่จดคำพูดแล้ว; body ที่ไม่มี → ใช้ preview) แล้ว `ore_ai::brief` เขียนเมลลง `<mail>` มีเลขกำกับ (ฉบับที่เกินงบ → `left_out`
  บอกผู้ใช้ใต้คำตอบ) → ไฟล์ที่เพิ่มไว้ถูกอ่านจาก disk (`Files`, ดูไฟล์แนบเป็น context) → `Task::Chat(Question)` → `chat::sent`
- **streaming** — worker ถามด้วย `Http::listen`: แต่ละส่วนที่มาเข้า `Listening::hear` (SSE ของแต่ละ provider → ข้อความที่เพิ่ม)
  แล้วเขียนลง `Coming` ที่หน้าต่างอ่านตอน poll (`chat::wrote`); จบแล้ว `Listening::end(status)` ให้คำตอบทั้งก้อนหรือ `Failure`.
  Stop ตั้งธงใน `Coming`: ผู้ฟังบอกพอ connection จึงถูกปิด ไม่รอคำตอบที่ไม่มีใครอ่าน. provider ที่ตอบทีเดียว (JSON ทั้งก้อน)
  ได้ผลเดียวกันผ่าน `end`
- **⌘J** — คีย์เดียวของผู้ช่วยทุกที่: ระหว่างเขียนเมล (`Dock::takes_text`) เป็น Write with AI… ของ composer ไม่ว่า keyboard
  อยู่ไหน, นอกนั้นเปิด/ปิดแผงข้างเมล; menu bar แสดงคีย์ข้างรายการเดียวเสมอ (`keys::offer` / `keys::composing`)
- **app (`app/assistant`)** — `Assistant::ask(Purpose, Task) -> AskId`: ยังไม่ Ready → `NotSetUp` ทันที; worker เริ่มไม่ได้ →
  คำตอบล้มทันทีแทนการค้าง. `poll_assistant` ส่งคำตอบตาม `Purpose` (`reader::summarized`, `reader::translated`,
  `composer::assisted`, `assistant::answered`, `settings::style_learned`), ขอรายชื่อ model เมื่อหน้า AI ต้องการ (`settings::wants_models`), รับผลของ keep/forget; `is_settled` รอ
  `Assistant::is_idle` (รวมคำถามที่ยังรออ่านเมล). `Outside::own` = `Http` ของ Ore + `SystemKeychain`, `Outside::memory` =
  `Offline` + `MemoryKeychain`; scene `settings-ai`, `settings-ai-claude`, `settings-ai-style` (เรียน style ของ account Work แล้วเปิด
  guide; section อยู่ใต้ fold ของหน้า — ดูด้วย `--script` ที่ scroll หน้า), `settings-ai-compatible`, `reading-summary`,
  `reading-summary-message`, `reading-translated`, `compose-assist`, `assistant`, `assistant-chat`, `assistant-adding`,
  `assistant-history` (สองแชตที่เก็บไว้ เมนูประวัติเปิดอยู่), `assistant-taking` (เมลที่ลากมาค้างอยู่เหนือแผง),
  `assistant-files` (ไฟล์หนึ่งเพิ่มแล้ว อีกไฟล์เป็นชิปแนะนำและอยู่ในรายการ `@`) ใช้ provider ของ demo ใน memory
  (ดูว่า request ทำงานกับอะไรจาก tag ที่ขึ้นบรรทัดของตัวเอง: `<mail>`, `<text>`, `<emails>`). demo มีเมลที่ account Work ส่งเอง
  3 ฉบับ (พอให้เรียน style) และ Personal 1 ฉบับ (แถวของมันบอกว่ายังน้อยเกินไป)

## Feature pattern

feature ทุกตัวหน้าตาเดียวกัน:

```rust
pub trait SidebarHost: 'static {               // สิ่งที่ feature ต้องการจาก app — เท่านั้น
    fn store(&self) -> &MailStore;
    fn selected_scope(&self) -> Scope;
    fn select_scope(&mut self, scope: Scope, tx: &mut Tx);
}

pub fn view<H: SidebarHost>(host: &H, scheme: &Scheme, footer: Option<El>) -> El   // generic เฉพาะที่ขอบ callback ของ El
```

(`SidebarHost` จริงมี `arrangement` / `arrangement_mut` / `keep_arrangement` ด้วย ดูหัวข้อ Sidebar)

- handler ใน view เป็น `move |host: &mut H, tx| host.select_scope(scope, tx)` — feature ไม่รู้ว่า `H` คือ `App`
- state ที่เป็นของ feature เอง (เมื่อมี) อยู่ใน struct ของ feature แล้ว host trait คืน `&FooState` / `&mut FooState`
- feature ไม่รู้จักกัน app เป็นคนประกอบ: `outbox::view` คืน El ที่ `shell/view.rs` ส่งให้ `sidebar::view` เป็น footer;
  overlay ของแต่ละ feature (`composer::overlays`, `outbox::overlays`, `settings::overlay`, `accounts::overlay`) วางใน layer
  ของหน้าต่างตามลำดับ
- **พฤติกรรมที่มี mode/phase** (drag, request/retry, compose/send, sync) ต้องเป็น state machine ชัด ๆ:
  `enum State` ที่แต่ละ variant ถือเฉพาะข้อมูลที่ valid + `fn step(&mut State, Event) -> Effects` ที่คืน effect
  ไม่ทำเอง (`rune::machine`) — ห้ามใช้ `bool`/`Option`/timestamp หลายตัวประกอบกันแทน mode

### เพิ่ม feature ใหม่

1. `features/<id>/` → crate ชื่อ `ore-feature-<id>`, `#![forbid(unsafe_code)]`, depend ได้แค่ `ore-core`, `ore-ui`, `rune`, `rune-kit`
2. เพิ่มใน `members` และ `[workspace.dependencies]` ของ root `Cargo.toml`
3. ประกาศ `<Name>Host` trait + `view`
4. `apps/desktop/Cargo.toml` เพิ่ม dependency → `hosts.rs` หรือ `hosts/<id>.rs` เพิ่ม `impl <Name>Host for App` → ถ้าเป็น pane เพิ่ม
   `Shows` แล้ววาดใน `hosts/workspace.rs`, ไม่งั้นวางใน `shell/view.rs`
5. `scripts/arch-check.sh`

## Data flow

**อ่าน:** `MailStore` → `*Host::store()` → `view` (ทุก frame ที่ state เปลี่ยน; idle window ไม่วาดอะไร)
- สิ่งที่ต้องรวมจากหลาย list (All Inboxes, All Mail) คำนวณครั้งเดียวต่อ `MailStore::revision()` ผ่าน `rune::Selector`
  (`message_list::rows`) ไม่ใช่ทุกแถว

**เขียน:** ปุ่ม/คีย์ → `MailIntent` → `ReaderHost::apply_to_rows` → `App::perform_on_rows` (`MailStore::reach`; เมนูของข้อความเดียว:
`apply` → `App::perform`) → `MailStore::apply` → `Undo` → `History`
- `perform` ดูแล selection: หา fallback ก่อน apply แล้วส่ง `Changed { fallback }` — ข้อความที่เลือกที่ออกจาก list (archive)
  หลุดไป ไม่เหลือก็เปิดแถวที่เลื่อนขึ้นมาแทนที่
- การเปลี่ยนทุกครั้งที่ undo ได้เข้า `History` (การ mark read เพราะเปิดอ่านไม่นับ); ⌘Z เอาอันใหม่สุดคืน, ปุ่ม Undo บน
  notice เอาคืนเฉพาะการเปลี่ยนที่ notice นั้นบอก (`ChangeId`) แม้มีการเปลี่ยนอื่นตามมา — ปลอดภัยเพราะ `MailStore::undo`
  คืนเฉพาะส่วนที่ยังเป็นอย่างที่การเปลี่ยนนั้นทิ้งไว้ (mailbox และ flag ทีละตัว) จึงไม่ทับการเปลี่ยนที่ใหม่กว่า
- ปฏิทินเดินทางเดียวกัน: `CalendarIntent` → `CalendarHost::change_calendars` → `App::change_calendars` → `CalendarStore::apply`
  → `Change` ที่มี notice เข้า `History` (`Change::Calendar`) พร้อม notice; `take_back_calendars` ปิด notice แล้ว
  `CalendarStore::undo` ซึ่งบอกปัญหาเมื่อเอาคืนไม่ได้แล้ว. เอา account ออก = ลืมการเปลี่ยนของมันทั้งเมลและปฏิทิน
  (`change.account`) และปิด notice ของมัน
- error จาก store และจาก disk/ลิงก์ไม่ panic: กลายเป็น notice ปัญหา (`Notice::Problem`) อยู่จนผู้ใช้ปิด

**ส่ง:** composer → `ComposerHost::save_draft` + `send` → `MailStore::queue` (Held) → `App::poll_outbox` → `send_due` →
`Mailer` (worker) → `Handed` + wake → `delivered` (file ใน Sent) | `not_delivered` (Retrying/Unsent) → `outbox::refresh` (ทุก poll)

**บันทึก:** `MailStore` จด journal → `App::poll` ส่ง `take_changes()` ให้ disk thread ทุก frame ที่มีการเปลี่ยน
(write-behind) → `App::close` ตอน quit/close เขียนที่เหลือ

**งานนอก UI thread:** `AppSpec::setup` ส่ง waker ให้ `App::setup`; disk thread หรือ worker ทำงานเสร็จแล้ว wake →
`App::poll` รับผลและเริ่มงานที่หน้าต่างต้องการตอนนี้ (เช่น body ของข้อความที่เพิ่งเปิด) → คืน `true` เฉพาะเมื่อสิ่งที่วาดเปลี่ยน
- `--settle` snapshot รอจน `App::is_settled` (เมลเปิดแล้ว, body มาครบ, รูป decode ครบ, ผลค้นหาและ excerpt มาครบ,
  sign-in ที่เริ่มแล้วจบครบ)
- **การเคลื่อนไหว** — หน้าต่างของ Rune ให้สิ่งที่ input ในหน้าต่างไม่ได้ก่อ (poll, `AppHandle::update`) ลงทันที; list
  เป็นข้อยกเว้นที่ผู้ใช้คาดหวัง: `App::poll` จด `message_list::shown` ตอนเริ่ม แล้ว `move_list` (`app/motion`) ขอ
  `Tx::animated` เมื่อ `Shown::moves_to` บอกว่า list บนจอขยับ — แถวที่ server เอาออกจางแล้วแถวล่างเลื่อนขึ้น, แถวที่สลับที่
  เลื่อน, ผลค้นหาที่หาครบ crossfade เข้ามา; การค้นที่แก้ (`Refine`) สลับแถวทันที และแถวที่แค่ดูต่าง (อ่าน, flag) ไม่ขยับ.
  แถวที่มาใหม่ลงที่ของมันทันทีไม่ว่าอะไรก่อ: growth stack ของ Rune ถือแถวของ list ที่คนกำลังอ่าน (ไม่ได้ปักท้าย) ไว้นิ่ง.
  และ commit ที่ไม่มีเหตุ (หรือ `instant`) ที่ตามมาระหว่างแถวกำลังออก ปิดที่ว่างของแถวนั้นทันที (`apply/growth.rs` ของ Rune
  ทิ้งแถวที่กำลังปิดเมื่อ `cut`) แม้ `Tx::instant` จะบอกว่าการเคลื่อนไหวที่ commit ก่อนเริ่มไว้ยังวิ่งต่อ: แถวจางที่เดิม
  แต่แถวล่างขยับขึ้นทีเดียว
  - ผลที่มาใน frame เดียวกับการพิมพ์ลงพร้อมการพิมพ์: commit ของการพิมพ์เป็น `instant` และ `instant` ชนะ `Tx::animated` ใน
    frame เดียวกัน
  - reader ก้าวไปเมลข้าง ๆ ใน list (ดู Conversation: `Arrival`) ด้วย entrance ของหน้า จึงขยับเฉพาะเมื่อคนก่อ (คลิก, ↑/↓,
    คีย์เดี่ยว); เมลที่เปิดเพราะสิ่งที่มาเอง (เช่น server เอาเมลที่เปิดออก) ลงที่ของมันทันที
  - test ของ app สร้างหน้าต่างผ่าน `rune::App::headless_runtime` จาก `spec()` เดียวกับ `run()` จึงใช้กฎ "การเคลื่อนไหวต้องมี
    เหตุ" แบบหน้าต่างจริง (`Runtime::new` ไม่ใช้). `Runtime::settle_all` ไม่ได้ลงทันที แต่ให้ commit ถัดไปลงทุกอย่าง: test ที่จะ
    ดูการเคลื่อนไหวต้องให้ frame หนึ่งรับไปก่อนการเปลี่ยนถัดไป (`rest` ใน `app/motion/tests.rs`)
  - การกดรันใน frame ถัดไป (`Runtime::click` วาด frame นั้นให้) และ server ในหน่วยความจำตอบทันจน `poll` ของ account (วน
    `try_recv` แล้วส่ง job ถัดไป) จบทั้ง pass ใน frame เดียวกัน — ยิ่งเครื่องยุ่งยิ่งทัน: test ไม่ดูสถานะ "กำลังทำ" หลัง click
    แต่ดูผลของมัน (เวลา `Status::Updated` ที่ใหม่กว่า) หรืออ่านสถานะใน `rt.update` ทันทีที่ขอ ก่อน frame ไหนรับคำตอบ
    (`get_mail_in_the_toolbar_checks_every_server_now`)

**sync:** `App::poll_sync` → `Syncing::wake` / `finished` บน UI thread (store) → `Job` → worker ของ account
(`ore_sync::run` ผ่าน `Session`) → `Done` + wake → `finished` (`apply_changes`, `answer`, `answer_save`) → `take_changes` (เมลกับ cursor ใน
transaction เดียว) → view; `SYNC_DUE` ปลุกเมื่อ pass, request หรือการหยุดพักถึงเวลา. session ต่อ server ใน worker เท่านั้น
**body จาก server:** reader แสดง → disk ไม่มี (`Done::Body(_, Ok(None))`) → `body_missing` → `Downloads::want` → worker
(`Session::source` + `ParsedMessage::content`) → wake → `poll_sync` (`set_body`/`set_file` → `take_changes` → disk) →
`Bodies::downloaded` → reader

**เพิ่ม account:** sheet → `Effect::SignIn(Attempt)` → `App::sign_in` (id ใหม่จาก `fresh_account_id`) → worker `ore-sign-in`
(`SignIn::sign_in` แล้ว `Keychain::write`) → `Signed` + wake → `take_signed_in` → `MailStore::add_account` → `take_changes` (disk)
และ `Syncs::follow` เริ่ม worker ของ account → `accounts::signed_in` ปิด sheet

## Notices (`app/notices`, `shell/notices`)

- **สองชนิด** — `Changed { what, change }` ("Archived", "Moved to Japan 2027" จาก `what_changed` เฉพาะ action ที่ย้ายเมล
  — read/flag เห็นอยู่แล้วที่แถว; ปฏิทิน: "Event added", "Event moved", "Event changed", "Events changed", "Event deleted",
  "Events deleted", "Event moved to Team", "Calendar removed" จาก `Notice` ของ `ore_calendar::Change` — คำตอบคำเชิญ
  และค่าของ Calendar Settings เห็นอยู่แล้วที่ event และในรายชื่อ) ปิดเองหลัง
  8 วินาที; `Problem(why)` อยู่จนปิด (role `alert`); ชนิดละอันเดียว อันใหม่แทนที่
- **เวลา** — rune-kit `ToastStack` (key = ชนิด): หยุดเดินขณะ pointer อยู่บน notice หรือหน้าต่างถูกซ่อน
  (`tx.window_visible()`), เดินต่อจากที่เหลือ; `App::poll` ปลุกหน้าต่างด้วย `tx.wake_at_key` ตอน `next_due` (ไม่มีก็ยกเลิก)
- **พูดได้ทุกที่** — `Notices::say` เก็บไว้ แล้ว `poll` (ซึ่ง rune เรียกหลังทุก handler ก่อนวาด) แสดงด้วยนาฬิกาของ frame นั้น
  โค้ดที่ไม่มี `Tx` (เช่น error ใน `open_message`) จึงบอกได้โดยไม่ต้องลากนาฬิกาผ่านทุกชั้น
- **เอาคืน** — การเปลี่ยนที่ถูก undo (⌘Z หรือปุ่ม) ปิด notice ของมันด้วย (`withdraw`) แม้ยังไม่ทันแสดง; ปุ่ม Undo บอกคีย์
  (`keys::UNDO`: ⌘Z / Ctrl+Z) เฉพาะเมื่อการเปลี่ยนนั้นเป็นอันใหม่สุด เพราะคีย์เอาคืนอันใหม่สุดเสมอ
- **วาง** — ลอยกลางล่างของที่ที่ pane อยู่ (ไม่ใช่ทั้งหน้าต่าง) ใต้ dialog; มีแต่ตัว notice ที่รับ pointer

## Design system (`ore-ui`)

- **8pt grid** — ระยะทุกค่ามาจาก `ore_ui::space` (`XS`=4 half-step, `SM`=8, `MD`=16, `LG`=24, `XL`=32); test ตรวจว่าทุก token อยู่บน grid
- **ภาษาออกแบบ** — มืดเป็นหลัก เงียบและโปร่ง: หน้าต่างทึบเกือบดำ (หรือเทาอ่อน) `bg_deep` → pane ที่สว่างขึ้นขั้นหนึ่ง `bg_base` → การ์ด → ช่องที่
  pane นั้นมีไว้เพื่อมัน (`raised`); แบบ Joined (`PaneStyle`) ทั้งหน้าต่างเป็น `bg_base` ผิวเดียว sidebar แถบบน และ pane คั่นกันด้วยเส้นบาง ชั้นน้อยลงหนึ่งขั้น; ความลึกมาจากขั้นของความสว่างและเส้นบาง 1 pt (เงาเดียวที่มีคือ `surface::lift`: y 1, blur 2 ใต้สิ่งที่ลอย);
  สีมาจาก "คน" (face) และ signal เท่านั้น ที่เหลือเป็นเทากลางล้วน; control เป็นสี่เหลี่ยมมุมมน (ไม่ใช่ capsule) ตาม `RADIUS`, มุมทุกผิวเป็น
  continuous corner และซ้อนกันแบบ concentric (รัศมีลูก = รัศมีแม่ − ระยะห่าง); state ทุกแบบเบา: hover = ink 5 %, press = ink 8 %,
  focus = เส้นบางสี `MUTED` (`PaletteFocus::Custom`) ไม่ใช่สีน้ำเงิน; กระจก (glass) ใช้กับ control ที่ลอยเท่านั้น สิ่งที่อ่านไม่เคยวางบนกระจก; **ไม่มี gradient**: ทุกผิวและทุก control
  เป็นสีเรียบสีเดียว (`theme::flat`: ปุ่มทึบ, switch และ radio ไม่มีเงาสะท้อน); ปุ่มทึบ (`Submit`) มีหนึ่งเดียวต่อ pane หรือ dialog
  นอกจาก New Message ของแถบบน
- **พื้นหน้าต่างและ shell** — `SplitView` ใช้ `bg_deep` เป็นพื้นทึบของหน้าต่าง (ทึบโดยตั้งใจ: หน้าต่างโปร่งทำให้ Rune ไม่ให้ present lease
  นอก UI thread ซึ่ง scroll และ hover ต้องใช้ — ความโปร่งและ blur จึงมีแต่ใน popup และ `glass` ที่ลอย); แถบแท็บใช้ `Scheme::tabs`
  (แท็บใต้ pointer เป็นสีทึบที่ wash ทำบนหน้าต่าง, แท็บที่เปิดเป็นผิวยก: `layer_01` ในมืด, `bg_base` ในสว่าง + เส้นขอบ `hairline` ผ่าน
  `TabItem::decorate`) เพราะ `TabStrip` ทาปลายแท็บทับตัวเอง; sidebar ที่ลอยทับ pane (หน้าต่างแคบ หรือที่พับไว้แล้วชี้ขอบหน้าต่าง) สว่างกว่า pane
  หนึ่งขั้น + เส้นขอบ `border_base` + เงา `lift` (`Scheme::shell`) ให้เห็นว่าอยู่คนละชั้น; ที่ dock ไว้ไม่มีพื้นของตัวเอง จึงเป็นพื้นหน้าต่าง.
  แถบบนเป็นของเนื้อหา ไม่ใช่ของทั้งหน้าต่าง (`toolbar_in_panel`): sidebar สูงเต็มหน้าต่างข้างทั้งแถบและ pane เส้นแนวตั้งของมันจึงลากถึงขอบบน
  ส่วนเส้นใต้แถบเป็นขอบบนของ `stage` (สีขอบของ `Scheme::shell`: ไม่มีเมื่อแยก, `hairline` เมื่อ Joined) เริ่มที่ขอบ sidebar
- **สี (ink + signal)** — `Theme::new(accent)` สร้าง `Kit` จาก `PaletteSeed` ของทุก scheme ครั้งเดียว (light: หน้าต่าง #EBEBEB,
  page #FFFFFF, การ์ด #F5F5F5, ink #141414 · dark: หน้าต่าง #0E0E0E, page #161616, การ์ด #1F1F1F, ink #EDEDED); ink ที่เงียบกว่ามีสองขั้น
  `MUTED` (#525252 / #AEAEAE) และ `FAINT` (#666666 / #939393) ซึ่งยังได้ 4.5:1 บนทุกผิว รวมแถวที่เลือก (เทาที่เข้มกว่านี้ เช่น #7A7A7A
  ไม่ถึง 4.5:1 บนแถวที่เลือก); เส้นขอบ `border_muted` ink 8 % (`hairline`) และ `border_base` ink 12 % (`theme::settle`); `Theme::ore()` = `Theme::new(Accent::Ore)`
  - **`Pages`** — `Scheme::pages` คือ Kit สว่างและ Kit มืดที่เมลวาดบนตามสีที่หน้าออกแบบไว้ ไม่ว่า appearance ไหน (ทั้งสองแบบมีใน
    ทุก `Scheme` และตาม contrast ของมัน)
  - **`tints`** — `Scheme::tints`: 8 สี OKLCH (`Tint { fill, ink }`: สีเรียบของวงกลม + สีตัวอักษรบนมัน) สำหรับ face, การ์ดของคนคนนั้น
    ใน overview (สีเดียวกับ face ของเขา ระดับเดียวจาง ๆ ทับ `layer_01`) และชนิดไฟล์ เท่านั้น;
    `Scheme::tint_of(name)` เลือกจากชื่อ (FNV-1a ของชื่อที่ trim และเป็น ASCII ตัวเล็ก) คนเดิมหรือนามสกุลไฟล์เดิมจึงได้สีเดิม
    ทุกที่ทุกครั้ง — `ore-ui` ไม่รู้ว่าชื่อนั้นคือ email
  - **รูปทรง** — `RADIUS` xs 6 (badge, ปุ่มไอคอน) · sm 10 (ปุ่ม, แท็บ, segmented, แถว, `cluster`) · md 12 (การ์ด, ช่องกรอก, `raised`) ·
    lg 20 (pane) · xl 28 (dialog): การ์ดใน pane ห่าง 8, ใน dialog ห่าง 16 จึงร่วมศูนย์กลางมุมกันพอดี; `theme::shapes` ตั้ง metrics ของ rune-kit
    (ไม่มีอะไรมนเกินครึ่งความสูง); popup เป็นกระจกฝ้า (blur 24, สีของมัน 88 %); `theme::soften` ให้ทุก elevation ของ kit เหลือขอบ + `lift`
  - **signal** ใช้เฉพาะ unread (วงแหวนรอบ face ที่มีของรอ, ตัวเลขของ overview, แท่ง "วันนี้"), flag และ "ตอนนี้" ของปฏิทิน (เส้นเวลาปัจจุบัน, วงกลมของวันนี้ในหัววัน mini month และ Year,
    ชื่อเดือนนี้ใน Year) เท่านั้น: control ที่เปิดอยู่ (switch, เครื่องหมายถูก) เป็นหมึก (`Accent::fills` → `bg_accent` ของ kit, สิ่งที่อยู่บนมันคือ
    `knob_on`) เว้นแต่ผู้ใช้เลือก accent ของเครื่องเอง ซึ่งใช้กับทั้งสองอย่างเหมือนแอปอื่น; ตัวอักษรบน signal
    เป็นสีขาว (`alternateSelectedControlTextColor` ของต้นฉบับ) จึงอ่านได้บน accent ทุกสี
  - **`Accent`** — `Ore`: ember (#E8501C / #FF6B3D) ของ Ore เอง | `Chosen(SystemAccent)`: accent ที่ผู้ใช้เลือกใน
    System Settings › Appearance แทน ember ทั้งสอง appearance เหมือนที่ AppKit ทำกับต้นฉบับ (หมึก และหน้าคงเดิม).
    `app/accent`: Rune ให้สีปัจจุบันของ accent (`rune::system_accent()`, อัปเดตและวาดหน้าต่างใหม่เองเมื่อผู้ใช้เปลี่ยน) แต่แยก
    Multicolor ออกจากสีน้ำเงินที่เลือกไม่ได้ (ทั้งคู่รายงานน้ำเงินของ macOS) Ore จึงถาม defaults ว่ามี `AppleAccentColor` ไหม
    (`AccentSetting::chosen`; ไม่มี = Multicolor ซึ่งให้แต่ละแอปใช้สีของตัวเอง) บน worker "ore-accent" — ตอน `App` เริ่มก่อน
    หน้าต่างแสดง (คำตอบมาก่อน frame แรก) และทุกครั้งที่ Ore กลับมาหน้าสุด (`App::focus`) เพราะการเลือกเกิดในแอปอื่น;
    `poll` → `App::take_accent` สร้าง `Theme` ใหม่เฉพาะเมื่อ `Accent` เปลี่ยน (สีที่ระบบเปลี่ยนก็ผ่านทางนี้). Windows และ Linux
    คง ember: Windows มี accent เสมอ ไม่เคยปล่อยให้แต่ละแอปเลือก, Rune บน Linux ไม่รายงาน accent; `Outside::memory`
    (demo, scene, test) ก็คง ember. scene `reading-accent` / `calendar-week-accent` ใช้ `AlwaysChosen` (ไม่มีหน้าต่างจริง
    จึงเป็นน้ำเงินของ macOS); test ใน `theme/tests.rs` และ `app/accent/tests.rs`
- **ตัวอักษร** — ใช้ `k.ty.*` ของ rune-kit (`ui` 13/20, `ui_medium`, `small` 11/16, `body` 14, `body_medium`); `ui_compact` ของ Ore
  เป็น 14/18 (ช่องกรอก, sidebar, เมนู, แท็บ: `theme::words`); ขนาดใหญ่มาจาก `ore_ui::display`:
  `hero` 72 (ตัวเลขเดียวที่หน้าพูดถึง), `title` 16 (ชื่อ pane, หัวเรื่องเมล, คำทักทาย), `figure` 22 (ตัวนับ), `heading` 15 (หัวของส่วน),
  `eyebrow` 11 ตัวพิมพ์ใหญ่ห่างตัว (ป้ายเหนือหัวข้อ) — ทุกตัวเป็น medium (`display::MEDIUM` 500) ไม่มีตัวหนา, ยิ่งใหญ่ยิ่งบีบช่องไฟ,
  โตตามขนาดที่ผู้ใช้อ่าน; test ใน `display/tests.rs`
- **surface** — `ore_ui::surface`: `pane(k, content)` (pane หนึ่งในหลายอันบนหน้าต่าง: `bg_base` + เส้นบาง `hairline` + `clip_soft(0.0)`),
  `card` (ผิวของตัวเองบน pane: `layer_01` + `hairline`), `raised` (ช่องเดียวที่หน้านั้นมีไว้เพื่อมัน เช่นช่องถามของผู้ช่วย: สว่างกว่า card),
  `tile` (การ์ดไม่มีขอบ หนึ่งในหลายอันที่เหมือนกัน), `glass(k, content, height, radius)`
  (กระจก: blur ฉากหลังใต้สีของมัน 92 % จึงอ่านออกแม้ลอยทับรูปสีขาว + ขอบ `border_base` + `lift` — แถบที่ลอย; `radius` ร่วมศูนย์กลางกับปุ่มบนมัน),
  `cluster` (กลุ่มปุ่มบนผิวทึบอันเดียว สูง `CLUSTER` 32 มุม `cluster_radius`), `lift(dark)` (เงาเดียวของสิ่งที่ลอย), `LINE` (เส้น 1 pt); test ใน `surface/tests.rs`
- **face** — `ore_ui::face`: `Face::new(initials).tint(..).logo(..).size(..).ringed(..).build(scheme)` — วงกลมขนาด `SMALL` 24 /
  `SIZE` 40 / `LARGE` 56: logo บน `logo_ground` หรือ initials บนสีเรียบของ `Tint`; `ringed` วาดวงแหวนสี `signal` รอบนอกโดยไม่กินที่
  (face ที่มีวงแหวนอยู่ตำแหน่งเดียวกับที่ไม่มี); `stack(faces, size, ground)` ซ้อน face เป็นกลุ่ม คั่นด้วยขอบสีพื้น; ซ่อนจาก assistive
  technology (ชื่ออยู่ข้าง ๆ); test ใน `face/tests.rs`
- **prose** — `ore_ui::prose` สำหรับเนื้อหาที่อ่านยาว (เนื้อหาเมล): ระยะระหว่าง block/รายการ, หัวข้อ 3 ระดับ, pre;
  ทุก style รับ `TextScale` — ขั้นคงที่ 80, 90, 100, 110, 125, 150, 175, 200 % (`bigger`/`smaller` เป็น `None` ที่ปลาย)
  ขยายเฉพาะขนาดตัวอักษรและความสูงบรรทัด (ปัดเป็น point เต็ม); ระยะระหว่าง block ยังอยู่บน grid และรูปคงขนาด
- **ไอคอน** — `ore_ui::icons` เป็น SVG 16pt `currentColor`
- **motion** — `ore_ui::motion`: สิ่งที่ทำซ้ำวันละหลายร้อยครั้งอยู่นิ่ง (การเลือก, scroll, พิมพ์) ยกเว้นเนื้อหาที่ก้าวไปหาตัวข้าง ๆ:
  `step_in(Some(edge))` เข้ามาจาก `edge` หนึ่งก้าว (`STEP` = `space::XL` ไม่ใช่ทั้งกรอบ จึงอ่านเป็นหน้าที่เลื่อนต่อ ไม่ใช่หน้าอื่น
  ทับ) พร้อมจางเข้า, `step_in(None)` แสดงที่ของมันทันที; `stepping(frame)` ให้สิ่งที่ออกหายทันทีและสิ่งที่เข้าขยับในกรอบ
  (`clip_soft(0.0)`); Reduce Motion ให้ Rune เล่นแค่การจาง. ใช้กับ reader (เมลถัดไปใน list); test ใน `motion/tests.rs`
  ยึด offset, การหายทันที และการจางอย่างเดียวภายใต้ Reduce Motion
- **ตรวจการเคลื่อนไหว** — `shell/motion_tests.rs` เล่นสิ่งที่ผู้ใช้ทำในหน้าต่างทั้งบาน (เพิ่ม ปิด ย่อ เรียกคืน ลาก pane, แท็บใหม่, เมลถัดไป,
  sidebar) ที่ 120 Hz ผ่าน `rune::motion_gate` ซึ่งหาสิ่งที่กระโดด ซ้อนกัน กระตุก หรือไม่หยุด; ข้อยกเว้นอยู่ใน `ALLOW` พร้อมเหตุผล
  และข้อที่ไม่มีอะไรใช้แล้วทำให้ test ตก. งานที่ขอจาก thread อื่นเข้าครบก่อนเฟรมถัดไปโดยนาฬิกาไม่เดิน (`Played::take_in`)
  และเฟรมที่คำตอบมาถึงต้องเหมือนเฟรมถัดมา ไม่มีอะไรโผล่แค่เฟรมเดียว;
  ผลจึงเหมือนเดิมไม่ว่าเครื่องจะยุ่งแค่ไหน. `MOTION_GATE=<ชื่อ cell>` เล่นเฉพาะ cell นั้น, `MOTION_GATE_OUT=<file>` เขียนรายงาน
- **panes** — `ore_ui::panes::Panes` ดูหน้าต่าง: แท็บและ pane; test ใน `panes/tests.rs` ยึดการแบ่งความกว้าง การลากช่องว่าง การลากสลับที่
  และทางเข้าออกของ pane
- **contrast** — `Theme` สร้างทุก `Scheme` ครั้งเดียวตอน launch: สอง appearance × สอง `Contrast` (`Standard`, `Increased`);
  shell เลือกด้วย `Contrast::of(cx)` (Increase Contrast ของ Mac, contrast theme ของ Windows, portal `contrast` ของ Linux) —
  scheme แบบ `Increased` ใช้ `Kit::increased_contrast` (คำและไอคอนที่จางเข้าใกล้หมึก, เส้นขอบเข้มขึ้น; หมึก หน้า และ signal
  คงเดิม) และบอก `contrast` ไว้ให้ view ที่จางหรือตีเส้นตามกฎของตัวเอง: event ในปฏิทินไม่จาง (จบแล้ว, ปฏิเสธ) และมีเส้นรอบทุกอัน
  (`Look::steps_back`, `Look::paint`)
- **popover** — `Scheme::new` เปิด `kit.popover_escape`: Escape ปิด popover (เช่น Outbox) แบบเดียวกับ menu และ dialog
- **format** — `ore_ui::format`: วันที่ในรายการ/header, `time_of_day` ("14:05"), ขนาดไฟล์; อ่านนาฬิกาด้วย `now()` และ zone ด้วย `zone()`
  (ระบบตอบครั้งหนึ่งแล้วจำไว้หลายนาที; `reread_zone()` ให้ครั้งถัดไปถามใหม่ — `App::focus` เมื่อหน้าต่างกลับมา และการสลับมา
  ครึ่งปฏิทิน เรียกมัน)
  - `short_date` (แถวใน list) นับเป็นวันบนปฏิทินใน zone ของผู้ใช้ ไม่ใช่ช่วง 24 ชั่วโมง: วันนี้ → เวลา ("09:41"), เมื่อวาน →
    "Yesterday", 2–6 วันก่อน → วันในสัปดาห์แบบสั้น ("Fri"), ก่อนนั้นในปีนี้ → "3 Dec", ปีก่อน → "3 Dec 2025"; เวลาในอนาคต
    (นาฬิกาตั้งผิด) แสดงวันที่
  - `last_days::<N>(now)` คือเที่ยงคืนที่เริ่ม N วันล่าสุดใน zone (นับถอยบนปฏิทิน จึงถูกแม้วันที่เปลี่ยนเวลาออมแสง) — สัปดาห์ของ
    overview; `weekday` / `weekday_initial` / `full_day` ("Saturday 5 December") และ `part_of_day(now).greeting()`
    ("Good morning" / "Good afternoon" / "Good evening")
  - `day_end` คือเที่ยงคืนถัดไปใน zone: list จำไว้ (`dates_until`) — `refresh` คืน true เมื่อวันที่นับจากเปลี่ยน (เที่ยงคืน, ตั้ง
    นาฬิกา, ย้าย zone) และ `dates_due` บอก app ให้ปลุกหน้าต่างตอนนั้น (`DATES_DUE`) แถวจึงไม่ค้าง "09:41" ของเมื่อวาน
- **widgets** — `ore_ui::widgets`: `selectable` (ข้อความที่ลากเลือกและ copy ได้ แถบคลุมเป็น `Kit::selection` ของ Kit ที่วาดมัน —
  แถบของ Rune เองเป็นขาว 20% ซึ่งมองไม่เห็นบนหน้าสว่าง; ทางเดียวที่ทำให้ข้อความเลือกได้ `El::selectable` ตรง ๆ clippy ไม่ให้),
  empty state, unread dot, avatar (initials บนวงกลม `layer_02`, ซ่อนจาก assistive technology เพราะชื่ออยู่ข้าง ๆ),
  `glyph_tile` (glyph สี accent บน tile `layer_02` มุมโค้ง 2/9 ของด้าน: mark ของ welcome และ guide ของ sheet account — ซ่อนจาก
  assistive technology เพราะคำอยู่ข้าง ๆ),
  `chip` (ป้ายเล็กปลายมนสูง `CHIP` 24: glyph + คำ), `marked_text` (คำที่ค้นเจอเป็นตัวหนา) และ `dialog_body` (เนื้อหาใน rune-kit `Dialog` เยื้องเท่า title/ปุ่ม
  ตาม `DialogMetrics::padding` เพราะ Dialog pad แค่ header กับ footer; `dialog_inset` คือระยะนั้น; `dialog_text` เมื่อเนื้อหา
  เป็นคำล้วน: ตัดขึ้นบรรทัดใหม่ในความกว้างของ dialog) และ `ellipsis_toggle`
  (จุดสามจุด `icons::ELLIPSIS` บน pill เงียบ ๆ แบบ "Show trimmed content" ของ Gmail: rune-kit `Button` GhostMuted ขนาด Mini บนพื้น
  `layer_02` รัศมีเดียวกับปุ่ม — hover/press ของปุ่มทาทับพื้นนั้น, `expanded` ค้างพื้นตอนกดตอนแสดงอยู่; ชื่อ "Show {name}"/"Hide {name}")
  และ `working_button` (`IconButton` GhostMuted ที่งานยังทำต่อหลังกด เช่น Get Mail: glyph ค้างที่เดิมจนงานนานถึง
  `CHECK_SHOWS_AFTER` (1 s, กฎเดียวกับเครื่องหมายใน sidebar) แล้ว `Loader` เข้าแทน — loader `enter_delay` และ glyph ออกด้วย
  `child_exit_motion` ที่หน่วงเท่ากัน; งานที่จบเร็วกว่านั้นไม่มีอะไรกระพริบ เพราะ glyph ที่กลับมาระหว่างออกกลับทันที และ loader
  ที่ยังรอหายไปโดยไม่มีใครเห็น)
- **keys** — `ore_ui::keys`: `Keys` (คีย์เดี่ยว + chord ของ action หนึ่ง), `Press` (คีย์ที่กด + ตัวที่พิมพ์เมื่อคีย์เดี่ยวใช้ได้),
  `Shortcut`/`ShortcutGroup` (สิ่งที่ Settings แสดง) — ไม่รู้เรื่องเมล ชื่อ action มาจาก feature

## Rules (scripts/arch-check.sh)

1. Rune pin แค่ใน root `Cargo.toml`, rev เดียวกันทุกบรรทัด (รวม `[patch.crates-io]`)
2. `crates/` ห้าม depend `features/` หรือ `apps/`; feature ห้าม depend feature อื่น, `apps/`, `ore-imap`, `ore-keychain`,
   `ore-mime`, `ore-net`, `ore-oauth`, `ore-smtp`, `ore-store`, `ore-sync`, `ore-update` หรือ `ore-webview` (`ore-core`, `ore-calendar` และ
   `ore-ai` เป็น domain ล้วน ใช้ได้)
3. feature crate ชื่อ `ore-feature-<folder>`
4. ทุก crate ของ Ore มี `#![forbid(unsafe_code)]` (FFI ในอนาคตแยกเป็น leaf module ที่ allow เฉพาะจุด)
5. ไฟล์ `.rs` ไม่เกิน 800 บรรทัด (test อยู่ใน `tests.rs` ข้าง ๆ)

## Bump Rune

1. ดู `git show <rev>:Cargo.toml` ใน repo Rune → เทียบรายการ `[patch.crates-io]`
2. เปลี่ยน rev ทุกบรรทัดใน root `Cargo.toml` + toolchain ใน `rust-toolchain.toml` ให้ตรงกับ Rune
3. `cargo check` ต้องไม่มี `Patch ... was not used` → `scripts/arch-check.sh`
