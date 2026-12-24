---
sources:
  - features/settings/src
  - crates/ore-ui/src/keys.rs
  - apps/desktop/src/shell/keys.rs
  - apps/desktop/src/app/icon.rs
---

# Settings และคีย์ (`features/settings`, `ore_ui::keys`, `shell/keys`)

เกี่ยวข้อง: [Menu bar](menu-bar.md), [Sidebar และ preferences](sidebar.md)

- **`Choices`** — สิ่งที่ผู้ใช้เลือกสำหรับทั้ง app: `appearance` (System/Light/Dark), `panes` (`PaneStyle`: Separate/Joined,
  แถว Panes ใต้ Theme), `remote_content` (Ask/Load), `sender_logos`
  (ดู [Avatars](../mail/avatars.md)),
  `undo_send` (`Duration` จาก `UNDO_SEND_CHOICES`: 0, 5, 10, 20, 30 s), `single_keys`, `unread_badge`, `notify_new_mail`
  (ดู [เมลใหม่](../sync/new-mail.md)), `inbox_tabs` (ดู [แท็บของ Inbox](../mail/inbox-tabs.md)); เปลี่ยนทีละ `Choice`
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
- **โหลดใหม่** — ⌘R (Ctrl+R) แบบหน้าเว็บ และ ⇧⌘N แบบ Apple Mail: Get All New Mail ในครึ่งเมล (จากช่องที่พิมพ์อยู่ก็ได้), Refresh
  Calendars ในครึ่งปฏิทิน ด้วยคีย์ชุดเดียวกัน. Reply จึงไม่ได้ ⌘R ของ Apple Mail แต่เป็น ⌥⌘R (ข้าง Reply All ⇧⌘R): ต้องมี chord
  เพราะเมื่อปิดคีย์เดี่ยว r ไม่ทำอะไร
- **สลับครึ่ง** — ⌃⌘1 / ⌃⌘2 (Show Mail / Show Calendar) บน Mac แบบ Swift; ที่อื่นเป็น Alt+1 / Alt+2 เพราะ ⌃⌘ เหลือ Ctrl
  ซึ่ง Ctrl+1–5 คือ view ของปฏิทิน (`mac_or`); Search (/ ⌘F) ไปที่ช่องค้นของครึ่งที่แสดง (ของปฏิทินอยู่หัว sidebar: sidebar ที่ซ่อนอยู่เปิดก่อน)
- **ขนาดตัวอักษร** — ⌘+ (และ ⌘= ซึ่งคือ ⌘+ ที่ไม่ได้กด Shift บนคีย์บอร์ด US; chord บนตัวอักษรที่ต้องกด Shift ตรงกันทั้งกดและ
  ไม่กด Shift), ⌘-, ⌘0; ทำงานจากช่องค้นและ composer ด้วยแบบเดียวกับ menu bar เพราะ field ไม่ได้ใช้คีย์เหล่านี้
- **chord เฉพาะ Mac** — `on_mac(chords)` (const) คืน chord บน Mac และไม่มีที่อื่น: ⌃⌘A/⌃⌘I บน Windows/Linux จะเหลือ Ctrl+A
  (เลือกทั้งหมด) และ Ctrl+Alt+ลูกศรเป็นคีย์เปลี่ยน workspace ของ desktop; `mac_or(mac, elsewhere)` (const) ให้ chord อื่นแทน
  นอก Mac (หน้าก่อน/ถัดไปของปฏิทิน ⌥⌘← / ⌥⌘→ เป็น Ctrl+PgUp / Ctrl+PgDn, สลับครึ่ง ⌃⌘1 เป็น Alt+1)
- **ทดสอบว่าคีย์ไม่ชนกัน** — ต่อครึ่ง: ครึ่งเมลคือทุกกลุ่มยกเว้นของปฏิทิน, ครึ่งปฏิทินคือของปฏิทิน + ของหน้าต่างที่
  `works_in(Calendar)` + ของ composer; chord เทียบด้วย `Chord::same_keys` บน platform นี้ (⌘ กับ Ctrl เป็นคีย์เดียวกันนอก Mac)
