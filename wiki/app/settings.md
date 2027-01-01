---
sources:
  - features/settings/src
  - apps/desktop/src/app/icon.rs
---

# Settings (`features/settings`)

เกี่ยวข้อง: [คีย์ลัด](shortcuts.md), [Sidebar และ preferences](sidebar.md)

- **`Choices`** — สิ่งที่ผู้ใช้เลือกสำหรับทั้ง app เปลี่ยนทีละ `Choice` ผ่าน `SettingsHost::make_choice` → `App::make_choice`
  เปลี่ยนค่าแล้วส่ง `Preference::Choice` ให้ worker เก็บ; มีผลทันทีที่ที่ใช้มัน แม้กับสิ่งที่เปิดอยู่แล้ว. อยู่สองหน้า แบ่งตามสิ่งที่มันเปลี่ยน:
  - **General** — Ore ในฐานะ app บนเครื่อง: หน้าตาของหน้าต่าง (ธีม, pane, แท็บ), สิ่งที่บอกนอกหน้าต่าง ([เมลใหม่](../sync/new-mail.md),
    [เตือนก่อน event](../calendar/alerts.md), เลขบนไอคอน), default mail app และ [Updates](updates.md)
  - **Mail** — list, [แท็บของ Inbox](../mail/inbox-tabs.md), การอ่าน ([Chat](../mail/chat.md), [web view](../mail/web-view.md),
    [รูปจากเว็บ](../mail/page.md), [logo](../mail/avatars.md)) และการส่ง
  - แถวที่ไม่มีผลกับสิ่งที่เลือกอยู่ไม่แสดง: Newest message on top มีเฉพาะขณะอ่านเป็น Chat, Show designed mail with เฉพาะระบบที่มี web view
- **ไอคอนของ app (`app/icon`)** — Dock บน Mac, taskbar บน Windows นับเมลที่ยังไม่อ่านใน inbox เท่ากับ All Inboxes ขณะ
  `unread_badge` เปิด (แถวใน Notifications ของ General; Linux ไม่แสดงอะไรบนไอคอน จึงไม่มีแถวนี้); `on_window` ส่ง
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
  - `DefaultMailApp` (app): lookup บน `Workers` ทีละครั้ง ("ore-mail-app"), future ของ
    `AppHandle::register_url_scheme("mailto")` ที่ `poll` ถามด้วย waker ของหน้าต่าง (`Wake::task_waker`), `is_settled`
    ให้ `--settle` รอคำตอบ; `LaunchServices` (macos.rs) ใช้ `NSWorkspace::URLForApplicationToOpenURL` (objc2 ที่ bind เป็น
    safe จึงไม่มี unsafe) เทียบ path ของ bundle ไม่ใช่ bundle id (build อื่นของ Ore ไม่นับ)
  - Windows/Linux ไม่มีแถว: Rune ถามไม่ได้ว่า app ไหนเปิดลิงก์ และบน Windows การเขียน `HKCU\Software\Classes\mailto`
    ไม่ชนะ UserChoice ที่ผู้ใช้เลือกไว้ จึงบอกว่า "เป็น Ore แล้ว" ไม่ได้แน่นอน — รอ installer ลงทะเบียน Ore กับระบบ
  - headless ไม่แตะระบบ: scene `settings-mail-app` ใช้ `DemoLinks` (Mail จน Ore ขอ)
- **theme** — `App::poll` บอกหน้าต่างด้วย `tx.set_color_scheme` เฉพาะเมื่อเปลี่ยน (`window_appearance`), ส่วน view ตัดสินเองว่ามืดไหม
  (`Appearance::is_dark(cx.system_dark())`) เพราะบาง platform บังคับ scheme แล้ว `system_dark` ไม่ตาม
- **panel** — `Settings { state: Closed { last } | Open { page } }`: เปิดคืนที่หน้าเดิม, `show` ได้เฉพาะตอนเปิด; rune-kit `Dialog`
  640×560 มี tab (`SegmentedControl::as_tabs`, `scrolls(false)`: ทุกหน้าพอดี panel เสมอ จึงไม่เลื่อนข้าง และขอบของร่องไม่ถูก
  clip) เหนือหน้าที่ scroll ได้ แต่ละหน้า และหน้าของแต่ละ account มี key ของตัวเองจึงเปิดที่บนสุด; ออกจากหน้าทางไหนก็ผ่าน
  `leave_page` ที่เก็บสิ่งที่พิมพ์ค้างและปิดเมนูของหน้า Calendar; เปิดด้วยปุ่ม gear ที่ footer ของ sidebar หรือ ⌘,
  (`settings::OPEN`); ระหว่างเปิด คีย์ของหน้าต่างไม่ทำงาน
