---
sources:
  - crates/ore-ui/src/keys.rs
  - apps/desktop/src/shell/keys.rs
  - apps/desktop/src/app/keymap.rs
  - features/settings/src/shortcuts.rs
---

# คีย์ลัด (`ore_ui::keys`, `shell/keys`, `settings/shortcuts`)

เกี่ยวข้อง: [Settings](settings.md), [Menu bar](menu-bar.md), [จัดการเมล](../mail/triage.md), [คีย์ของปฏิทิน](../calendar/finding-and-settings.md)

## ตารางและคีย์ของผู้ใช้

- **ตารางเดียวต่อเจ้าของ** — แต่ละ feature มีตาราง `Binding { name, command, keys }` ของตัวเอง หน้าต่างมี `WINDOW`/`TABS`/`VIEW`/
  `LIST`/`GO`/`PICK`; `keys` คือคีย์ที่ Ore มากับมัน. ทุกที่ที่อ่านหรือแสดงคีย์ต้องถามผ่าน `Keymap` (คีย์ที่ผู้ใช้เปลี่ยน ทับตาราง) ห้ามอ่าน
  `binding.keys` ตรง ๆ ไม่งั้นปุ่มหนึ่งบอกคีย์หนึ่งแต่หน้าต่างรับอีกคีย์:
  - อ่านคีย์: `Keymap::find` → `Keys::matches(Press, tx)` — คีย์เดี่ยวเทียบกับ `Press::single` (ตัวที่พิมพ์บน layout ใดก็ได้ เป็น `None`
    เมื่อคีย์เดี่ยวปิดอยู่ มีที่พิมพ์ หรือกด ⌘/Ctrl/⌥), chord เทียบด้วย `Chord::matches_tx`
  - tooltip และเมนู: `Keyboard::hint` (จาก `*Host::keyboard()`) — คีย์เดี่ยวเมื่อเปิดอยู่ ไม่งั้น chord แรก เขียนแบบที่ระบบเขียน
    (`Chord::label`: ⇧I บน Mac, Shift+I ที่อื่น) เพราะ `MenuItem::shortcut` ของ rune-kit แสดงข้อความตามที่ให้
  - หน้า Shortcuts: `shortcuts(keymap)` ของแต่ละเจ้าของรวมเป็น `SettingsHost::shortcuts` แสดงตามชื่อคีย์ของ platform
    (`Chord::keycaps_on`); คีย์เดี่ยวจางลงเมื่อปิด. คำสั่งที่ไม่มีคีย์มาให้ (Summarize, Translate) ก็อยู่ในรายการ ให้ผู้ใช้ตั้งเอง
- **`Binding::name` เปลี่ยนไม่ได้** — คีย์ของผู้ใช้เก็บใต้ชื่อนี้ (`shortcuts.keys` ใน `prefs.json`: ชื่อ → `["e", "g i", "mod+shift+r"]`, `[]` =
  เอาคีย์ออกหมด). ย้าย เปลี่ยนชื่อที่แสดง หรือเปลี่ยนคีย์ที่มากับ Ore ได้โดยของผู้ใช้ไม่หาย. เก็บเฉพาะที่ต่างจากตาราง จึงได้คีย์ใหม่ของ Ore เมื่อไม่เคยเปลี่ยน;
  ค่าที่อ่านไม่ออกเป็นคีย์ที่มากับ Ore
- **ไม่มีคีย์ไหนทำสองอย่างในที่เดียวกัน** — `Reads` บอกว่าคีย์ถูกอ่านที่ไหน (`Mail`, `Calendar`, `Window`, `Writing`) และ `Shortcut::clashes` ว่า
  สองอันอยู่ที่เดียวกันจนชนไหม: ครึ่งเมลกับครึ่งปฏิทินใช้คีย์เดียวกันได้ ของหน้าต่างชนกับทุกที่. คีย์เดี่ยวกับคู่ที่มันนำ (g กับ g then i) ก็ชน
  เพราะตัวแรกต้องรอตัวหลังเสมอ. ที่ตั้งใจให้ซ้ำอยู่ใน `OVER`: New Event ทับ New Message ขณะปฏิทินแสดง, Write with AI ทับผู้ช่วยขณะเขียนเมล
- **คีย์ที่ผู้ใช้เลือกมาก่อน** — `Keymap::give_way` ตอนเริ่ม Ore และตอนเปิดแท็บ: คำสั่งที่ผู้ใช้ไม่เคยเปลี่ยนสละคีย์ที่ผู้ใช้ให้คำสั่งอื่นไปแล้ว. รุ่นใหม่ที่
  เพิ่มคีย์ หรือแท็บที่เพิ่งเปิด จึงไม่แย่งคีย์ของผู้ใช้

## เปลี่ยนคีย์ใน Settings › Shortcuts

- **state machine `Changing`** — `Idle` → กดแถว → `Recording` รอคีย์ → ใช้เลย หรือ `Asking` เมื่อคำสั่งอื่นมีคีย์นั้นอยู่ → `Idle`;
  `RestoringAll` ถามก่อนคืนทุกอัน. `step` คืน `Vec<Change>` ให้ทำพร้อมกัน จึงไม่มีช่วงที่สองคำสั่งมีคีย์เดียวกัน
- คีย์เดี่ยวแทนที่คีย์เดี่ยว, chord แทนที่ chord ทั้งหมด: เปลี่ยนอย่างหนึ่งไม่เสียอีกอย่าง. คำสั่งที่ถูกเอาคีย์ไปเสียเฉพาะคีย์ที่ซ้ำ
- g หรือ * รอตัวที่สองเฉพาะคำสั่งของเมล และเฉพาะขณะยังมีคำสั่งที่ใช้มันนำ: ที่อื่นอ่านทีละคีย์
- ไม่รับ: คีย์เดี่ยวขณะปิดคีย์เดี่ยว, คีย์เดี่ยวของคำสั่งที่ใช้ขณะเขียน (มันพิมพ์ลงข้อความ), Space (มันกดปุ่มที่ focus), และคีย์ของระบบหรือของข้อความ
  (`is_kept`: ⌘Q, ⌘C, Alt+F4…) เว้นแต่ Ore มากับคีย์นั้นอยู่แล้ว
- ช่องที่รอคีย์อ่าน `KeyEvent` เอง ก่อนคีย์ของหน้าต่าง (Settings เปิดอยู่ หน้าต่างจึงไม่รับอยู่แล้ว). `.autofocus()` ของ Rune ไม่ทำงานกับสิ่งที่ mount
  ทีหลังใน modal ที่เปิดอยู่ จึงเรียก `tx.focus` จาก handler; เลิกแล้ว focus กลับไปที่แถว. ช่องที่เสีย focus เลิกรอ
- **ขีดจำกัด** — บน Mac คีย์ที่ AppKit รับเอง (⌘Q, ⌘H) อาจมาไม่ถึงช่อง คนจึงไม่เห็นว่าทำไมใช้ไม่ได้ (ยังไม่ได้ลองบนเครื่องจริง). tooltip ของปุ่ม sidebar ไม่บอกคีย์เมื่อผู้ใช้
  เปลี่ยนมัน เพราะ `SidebarToggle::shortcut` ของ rune-kit รับแค่ `&'static str`

## อ่านคีย์

- **คีย์สองตัวแบบ Gmail (`ore_ui::keys::Lead`)** — `Keys::then(lead, key)` (g then i, * then u): state machine
  `Lead { Idle | Waiting { key, since } }`, `step(typed, now, leads) -> Led { Waits | Key { lead } }`; lead รอคีย์ถัดไปไม่เกิน
  `LEAD_WAIT` (1.5 s) แล้วปล่อยเสมอ ไม่ว่าคีย์นั้นจะเป็นอะไร; `Press::led` คือ lead ที่รอคีย์นี้อยู่ และ `Keys::matches` ต้องการ lead
  ตรงกัน (i หลัง g ไม่ใช่ Move to Inbox); อ่านเฉพาะครึ่งเมล (ปฏิทินมี g ของตัวเอง); Settings แสดง "G then I"; lead
  คือตัวแรกของคู่ที่มีอยู่ตอนนั้น (`Keymap::leads`): เปลี่ยนคู่ของ g หมดแล้ว g เป็นคีย์ธรรมดา. ตาราง `GO` (g i/s/t/d/a → All Inboxes, Flagged, All Sent, Drafts ของ account ที่แสดงหรือ
  account แรก, All Mail) และ `PICK` (* a/n/r/u/s/t); j/k (Older/Newer, `message_list::move_on`) แยกจาก ↓/↑ (Next/Previous ที่เลือก
  ทีละแถวแบบ list ของระบบ); x, o/Return, u/Escape, z/⌘Z, ? (Settings › Shortcuts); composer ส่งด้วย ⌘Return (Gmail) หรือ ⇧⌘D
- **ลำดับใน `shell::on_key`** — sidebar (เฉพาะ chord: สิ่งที่ถามอยู่อาจรับคีย์เดี่ยว) → (มีอะไรถามหรือ Settings เปิดอยู่ `keys::asking`: จบ — รวมเมนูของปฏิทินและ
  Go to Date… ที่เปิดอยู่ `CalendarHalf::is_asking`) → Write with AI ขณะเขียนเมล → ขณะผู้ใช้อยู่ในปฏิทิน (`App::half`) ตารางของปฏิทิน (`calendar::keys::command_for`) ก่อน
  และคีย์ที่ปฏิทินมีเป็นของมันเท่านั้น แม้จะไม่ได้ทำอะไร (⌘+ ที่สุดแล้วไม่ไปขยายตัวอักษรของเมลที่ซ่อนอยู่) → ตารางของหน้าต่าง
  เฉพาะ action ที่ทำงานในครึ่งนั้น (`Action::works_in`: Get Mail, ผู้ช่วย, ขนาดตัวอักษร และคีย์ของ list เป็นของครึ่งเมล; New Message,
  Search, Undo, Settings, แท็บ, สลับครึ่ง, sidebar ทำงานทั้งสองครึ่ง; ขณะมีที่พิมพ์ หรือ keyboard อยู่ใน composer แม้บนปุ่มของมัน (`composer::holds_keyboard`) ทำงานเฉพาะที่
  `Action::while_typing` บอก และเฉพาะคีย์ที่กด ⌘/Ctrl/⌥ ด้วย เพราะผู้ใช้อาจตั้งคีย์อย่าง F5 หรือลูกศรที่ field ใช้เอง) → ระหว่างพิมพ์: ของ field → ขณะครึ่งเมลแสดง `reader::on_key`
  → คีย์เลื่อนหน้า
- **คีย์เลื่อนหน้า (`ore_ui::keys::Paging`)** — Space / ⇧Space, PgDn / PgUp, Home / End เลื่อนข้อความที่เปิดอยู่ หรือ list เมื่อไม่มีข้อความเปิด (หรือเลือกไว้หลายฉบับ)
  โดยไม่เลือกอะไร แบบ Gmail ใน browser. ถ้าปล่อยให้ Rune ทำ มันเลื่อนสิ่งที่ mouse วางอยู่ หรือสิ่งแรกในหน้าต่างที่เลื่อนได้ ซึ่งคือ sidebar และ Space ไม่ทำอะไรเลย
  (`page_scroll`, `rune-runtime/src/runtime/input/keys/scroll.rs`). สิ่งที่ถือ focus อยู่ได้คีย์ก่อนเสมอ: Space กดมัน และ PgDn เลื่อนที่ที่มันอยู่.
  ตั้งเองไม่ได้และไม่อยู่ในหน้า Shortcuts เพราะเป็นของระบบ แต่คำสั่งที่ผู้ใช้ให้คีย์ PgDn ไว้มาก่อน
- **Escape ของ list** — Close Message (`LIST`, `message_list::close` → `Choice::Close`) ได้ Escape หลังทุกอย่างที่อยู่หน้ามัน:
  การลากที่กำลังลาก (Rune กิน Escape ที่ยกเลิกการลาก divider ก็คืนที่เดิมโดยข้อความยังเปิด), popover/dialog/Settings
  (`keys::asking`), ช่องค้นหา (ล้างก่อน ว่างแล้วออกจากช่อง Escape ถัดไปจึงถึงหน้าต่าง), แล้วจึงปิดข้อความ; ครึ่งปฏิทินมี
  Deselect Event ของตัวเอง. ไม่อยู่ใน menu bar (แบบ Deselect Event) แต่อยู่ในหน้า Shortcuts
- **แท็บ (`TABS`)** — คีย์ของ browser: ⌘T แท็บใหม่, ⌘W ปิดแท็บ และ[ไม่ปิดหน้าต่างเมื่อเหลือแท็บเดียว](workspace.md),
  ⌃Tab / ⌃⇧Tab แท็บถัดไป/ก่อนหน้า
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
- **ทดสอบว่าคีย์ไม่ชนกัน** — ทุกคู่ในรายการของ Settings ผ่าน `Shortcut::clashes` อันเดียวกับที่ถามผู้ใช้; chord เทียบด้วย
  `Chord::same_keys` บน platform นี้ (⌘ กับ Ctrl เป็นคีย์เดียวกันนอก Mac)
