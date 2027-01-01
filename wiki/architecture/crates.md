---
sources:
  - Cargo.toml
---

# แผนที่ crate

เกี่ยวข้อง: [หลักการและชั้น dependency](overview.md), [Feature pattern](features.md)

หนึ่งบรรทัดต่อ crate พอให้รู้ว่าเปิดที่ไหน. รายละเอียดของแต่ละไฟล์อยู่ใน `//!` ที่หัวไฟล์ ไม่จดซ้ำที่นี่

## apps

- `apps/desktop` (`ore-desktop`, binary `ore`) — composition root: ที่เดียวที่ทุก feature มาเจอกัน
  - `src/app.rs`, `src/app/` — state ของหน้าต่าง และงานที่แตะ disk, network หรือระบบ ซึ่งรันบน worker
  - `src/hosts.rs`, `src/hosts/` — `impl <Name>Host for App` ของแต่ละ feature
  - `src/shell/` — หน้าต่าง: แถบบน, sidebar, ตารางคีย์, เมนู ([แท็บและ pane](../app/workspace.md))
  - `src/testing.rs` — Ore ในหน้าต่าง headless สำหรับ test
  - `bundle/` — `Info.plist`, ไอคอน และ desktop entry ที่ release ใส่ในแต่ละ platform
- `apps/patch` (`ore-patch`) — เครื่องมือของ release: ทำ patch จาก Ore ตัวเก่าเป็นตัวใหม่ และพิสูจน์ว่ามันได้ตัวใหม่จริง ([Release](../tooling/release.md))
- `apps/setup` (`ore-setup`) — ตัวติดตั้งของ Windows: โปรแกรมเล็กที่ติดตั้ง Ore จาก zip ที่ต่อท้ายมันอยู่ กับ `ore-setup-pack` ที่ประกอบทั้งสองเป็น `setup.exe`;
  ไม่มีหน้าต่าง ไม่ depend feature ใด ([Release](../tooling/release.md))

## features

แต่ละอันคือ `ore-feature-<id>` และไม่ depend กัน

- `accounts` — sheet เพิ่ม account และ sign in ใหม่, หน้า welcome ([เพิ่ม account](../accounts/adding.md))
- `assistant` — แชตข้างเมล ([แชตกับผู้ช่วย](../app/assistant-chat.md))
- `calendar` — หน้าของปฏิทิน, รายละเอียดและ editor ของ event ([หน้าของปฏิทิน](../calendar/views.md))
- `composer` — dock ของเมลที่กำลังเขียน ([Composer](../writing/composer.md))
- `message-list` — แถวของเมล, การเลือก, ช่องค้น, แท็บของ Inbox ([เลือกเมล](../mail/selection.md), [ค้นหา](../mail/search.md))
- `outbox` — เมลที่ยังไม่ไป ([Outbox](../writing/outbox.md))
- `reader` — conversation, เนื้อหา, ไฟล์แนบ, triage ([Conversation](../mail/conversation.md), [จัดการเมล](../mail/triage.md))
- `settings` — Settings ทุกหน้า ([Settings](../app/settings.md))
- `sidebar` — mailbox และจำนวนที่ยังไม่อ่าน ([Sidebar](../app/sidebar.md))
- `workspace` — แท็บและ pane: รู้ว่า pane แสดงอะไร ไม่รู้ว่าแสดงอย่างไร ([แท็บและ pane](../app/workspace.md))

## crates

domain ล้วน ไม่มี UI หรือ I/O; feature ใช้ได้:

- `ore-core` — เมล: account, mailbox, message, `MailIntent`, `MailStore`, state machine ของ sync และ outbox
- `ore-calendar` — ปฏิทิน: เวลา, การซ้ำ, `CalendarStore`, iCalendar ([Event](../calendar/events.md), [การซ้ำ](../calendar/recurrence.md))
- `ore-ai` — ผู้ช่วยบน key ของผู้ใช้: prompt, request และคำตอบของแต่ละ provider ([ผู้ช่วย AI](../app/assistant.md))

ส่วน UI ที่ใช้ร่วม:

- `ore-ui` — design system บน rune-kit ไม่รู้เรื่องเมล ([Design system](../design/design-system.md))
- `ore-layout` — ตำแหน่งของทุกอย่างบนหน้าเมล แบบที่ browser วาง; ไม่รู้จัก Rune ([จัดหน้าเมล](../mail/layout.md))
- `ore-page` — วาด `Document` ที่จัดแล้วให้ reader และ composer ([หน้าเมลที่วาด](../mail/page.md))

ของ app เท่านั้น:

- `ore-mime` — รูปแบบเมล RFC 5322/MIME ([Mail format](../mail/format.md))
- `ore-store` — SQLite ([เมลบน disk](../storage/database.md))
- `ore-sync` — session ของแต่ละ provider และ worker ([Sync ต่อ account](../sync/account-sync.md))
- `ore-imap`, `ore-smtp`, `ore-net` — protocol และ connection ([คุยกับ mail server](../accounts/connections.md))
- `ore-oauth` — sign in ผ่านเว็บ ([Sign in ผ่านเว็บ](../accounts/web-sign-in.md))
- `ore-keychain` — secret ในที่เก็บของระบบ ([รหัสผ่าน](../accounts/passwords.md))
- `ore-seal` — ข้อความที่แอปมีติดตัวแต่เปิดได้ด้วย code เท่านั้น ([client ที่ Google](../accounts/google-clients.md))
- `ore-update` — updater ([อัปเดต Ore](../app/updates.md))
- `ore-webview` — หน้าเมลใน web view ของระบบ ([หน้าเมลใน web view](../mail/web-view.md))

## scripts

- `arch-check.sh` — กฎของชั้น, pin, ชื่อ, `unsafe` และขนาดไฟล์
- `wiki-check.sh` — ลิงก์, index, `sources:` และขนาดของหน้า wiki
- `release/` — build และ publish ของแต่ละ platform ([Release](../tooling/release.md))
- `dmg/`, `windows/` — สร้างพื้นหลังของ DMG และ `Ore.ico`
