---
sources:
  - Cargo.toml
  - apps/desktop/src/lib.rs
  - apps/desktop/src/shell
  - features
  - crates
---

# โครงสร้าง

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
