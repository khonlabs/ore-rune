---
sources:
  - features/sidebar/src
  - apps/desktop/src/app/prefs.rs
  - apps/desktop/src/app/layout.rs
---

# Sidebar และ preferences (`features/sidebar`, `app/prefs`)

- **`Arrangement`** — สิ่งที่ผู้ใช้จัด sidebar: ลำดับของ view ข้าม account (`View`: All Inboxes, Flagged, All Sent, All Mail
  — เก็บครบทุกตัวแม้ตัวที่ซ่อนอยู่ จึงอยู่รอดแม้ account มาและไป) และ account ที่ปิดไว้; feature ไม่รู้ว่าเก็บที่ไหน: ให้ host
  เป็นค่าธรรมดา (`order()` ชื่อคงที่เช่น `"all-inboxes"`, `closed()` เป็น `AccountId`) แล้วรับคืนด้วย `restore` ซึ่งไม่ล้ม:
  ชื่อที่ไม่รู้จักหรือซ้ำถูกข้าม view ที่ขาดต่อท้ายตามลำดับมาตรฐาน
  - ลาก view ด้วย rune-kit `Reorder` (`ReorderLanding::HalfRow` แบบ sidebar ของ desktop): `move_view` ย้ายในหมู่ที่แสดง
    ตัวที่ซ่อน (All Sent เมื่อมี account เดียว) คงที่ของมัน; กดโดยไม่ลากยังเป็นการเลือก
  - กดชื่อ account ปิด mailbox ของมันออกจากสายตาและเปิดคืน (`SidebarSection::on_toggle`, header บอก expanded)
  - badge: All Inboxes นับที่ยังไม่อ่าน, Flagged นับที่ flag ไว้ (สิ่งที่รอผู้ใช้; `MailStore::count`),
    All Sent / All Mail ไม่นับ; mailbox นับ unread เฉพาะที่เมลมาถึง (Inbox, Important, Custom)
  - จัดใหม่ทุกครั้ง → `SidebarHost::keep_arrangement` → app เก็บ
- **ลากเมลมาวางบน mailbox (`sidebar/taking`, `ore_core` `store/moving.rs`, `app/filing`)** — แถว mailbox ของ account รับ `Carried`
  ที่ลากออกจาก list (ดู [ลากเมลมาวาง](assistant-chat.md)); view ข้าม account ไม่รับ และยังลากเรียงกันได้เหมือนเดิม
  - **กติกาอยู่ใน core ตาม role** — `MailStore::file_into(messages, to, open, conversations, now) -> Option<MailIntent>`:
    ไปที่ไหนคือทำอะไรเป็นของ `move_to` ตัวเดียวกับเมนู Move to… (ดู [จัดการเมล](../mail/triage.md)); ปลายทางที่รับได้ใช้กติกา
    เดียวกับ `move_targets` และ `None` เมื่อไม่มีอะไรเปลี่ยน (`would_change`)
  - **ไปไกลแค่ไหนใน conversation** — `MailStore::reach(action, messages, conversations)` กติกาเดียวกับคำสั่งของ reader: Trash พา
    reply ของผู้ใช้ไปด้วย, Archive และย้ายไปโฟลเดอร์พาที่อยู่ใน Inbox ออกด้วย
  - **แถวที่ไม่รับก็ไม่บอกว่ารับ** — `accepts_payload` ถาม `SidebarHost::takes` จึงไม่มี hover; แถวที่รับเปลี่ยนสีแบบแท็บของ Inbox
    ระหว่างที่เมลค้างอยู่ (`Arrangement::held_over` ล้างเมื่อปล่อย ลากออก หรือ Escape); ปล่อย → `SidebarHost::file` →
    `App::filing` → `App::perform_on_rows` (notice, Undo, สิ่งที่เลือก และคำขอถึง server เหมือน triage อื่น)
  - scene `filing` แสดงแถวที่มีเมลค้างอยู่
- **preferences (`app/prefs.rs`)** — `prefs.json` ใน config folder ของ Ore ผ่าน `rune::prefs::Prefs`:
  - อ่านครั้งเดียวตอนสร้าง `App` ก่อน frame แรก เพราะ frame แรกแสดงมัน (ไฟล์ไม่กี่บรรทัด) — ครั้งเดียวที่ UI thread อ่านไฟล์
  - `Preferences::keep(Preference)` ส่งให้ worker (`rune::task::serve("ore-prefs")`) เขียนตามลำดับที่เปลี่ยน; `close` ตอน quit รอที่ยังไม่ได้เขียนไม่เกิน 2 s แบบเดียวกับเมล
  - เขียนไม่ได้ → `Writer` เก็บค่าล่าสุดของแต่ละ key ไว้ ลองใหม่ก่อนงานถัดไปและตอนปิด และบอกครั้งเดียวต่อช่วงที่ล้ม (notice ปัญหา). Rune เองเก็บค่าที่เขียนไม่ได้ไว้แค่ใน memory
    และทิ้งมันเมื่อ `set` ถัดไปสำเร็จ
  - ไฟล์ที่อ่านไม่ได้ Rune เปิดเป็นไฟล์ว่างโดยไม่บอก (ที่ไม่ใช่ JSON ถูกย้ายไปเป็น `prefs.json.bad`) — `unread` ดูหลังเปิดและบอกครั้งเดียวผ่านทางเดียวกับที่เขียนไม่ได้ (`Preferences::failure`)
    พร้อมที่อยู่ของไฟล์เดิม
  - `shortcuts.keys` และ `ai.styles` อ่านทีละรายการ: รายการที่อ่านไม่ออกไม่พาที่เหลือหายไป และอยู่ในไฟล์ตามเดิมเมื่อเขียนรายการอื่น
  - ค่าที่อ่านไม่ได้ (ชนิดผิด หรือค่านอกตัวเลือก เช่น undo send ที่ไม่อยู่ใน `UNDO_SEND_CHOICES`) เป็นค่าเริ่มต้นของมัน;
    key คงที่: `sidebar.order`, `sidebar.closed-accounts`, `appearance`, `window.panes`, `reading.load-remote-content`,
    `sending.undo-send-seconds`, `shortcuts.single-keys`, `shortcuts.keys` ([คีย์ลัด](shortcuts.md)), `reading.text-scale-percent`, `inbox.tabs` — หนึ่ง key ต่อหนึ่ง `Choice`
    เพราะทุก `set` เขียนทั้งไฟล์
  - ขนาดตัวอักษรของเนื้อหาเมล (`Preference::TextScale`, `App::scale_text`) ไม่ใช่ `Choice` ของ Settings แต่มาจาก View
    menu และคีย์ ⌘+ ⌘- ⌘0; เก็บเป็น percent, ค่าที่อยู่ระหว่างขั้นหรือนอกช่วงลงที่ขั้นใกล้สุด (`TextScale::nearest`)
  - demo, snapshot และ test ใช้ `Prefs::memory()` จึงไม่แตะ preferences ของผู้ใช้; test ที่ต้องการไฟล์ใช้ `Prefs::at`
- **หน้าต่างจัดไว้อย่างไร (`app/layout.rs`)** — `Layout`: กรอบบน desktop (`Frame`), ความกว้างของ sidebar และว่าแสดงอยู่ไหม;
  key `window.frame`, `sidebar.width`, `sidebar.shown`; แท็บและ pane เก็บข้าง ๆ กัน (`window.tabs`, ดู [แท็บและ pane](workspace.md))
  - เก็บตอนปิด (`App::close` → `keep_layout`) ไม่ใช่ทุกครั้งที่เปลี่ยน เพราะการลากเปลี่ยนมันหลายครั้งต่อวินาที; กรอบล่าสุดมาจาก
    `on_placement` (`App::placed`) ซึ่งไม่ทำให้หน้าต่างวาดใหม่
  - `Frame` คือ `rune::WindowPlacement` ในรูปที่ serde เขียนได้ (pixel ของระบบ, จอและพื้นที่ที่ระบบให้หน้าต่าง); เปิดครั้งหน้า
    `Frame::placement` จัดกรอบให้อยู่ในพื้นที่นั้น: ใหญ่กว่า → เล็กลงพอดี (title bar และขอบคงอยู่), ล้นขอบ → เลื่อนเข้ามา;
    หน้าต่างที่ maximize หรือเต็มจอปล่อยให้ระบบจัด; ถูกเก็บไว้ใน Dock ก็เปิดแบบแสดง; จอที่ไม่อยู่แล้ว Rune ทิ้งตำแหน่งเอง
  - `lib.rs` สร้าง `App` ก่อนหน้าต่าง (`rune::App::init`) เพื่อให้ `window_placement` รู้กรอบก่อนหน้าต่างเปิด — ไม่มีการกระโดด
    หลังเปิด และ preferences ยังอ่านครั้งเดียว
  - ค่าที่อ่านไม่ได้ (ไม่ใช่ตัวเลข) เป็นค่าเริ่มต้น; ความกว้างของ sidebar ถูกจำกัดในช่วงที่ลากได้ (184–360)
    และดับเบิลคลิกขอบยังกลับไปที่ 240
