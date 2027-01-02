---
sources:
  - crates/ore-core/src/account.rs
  - crates/ore-core/src/store/accounts.rs
  - features/settings/src/accounts.rs
  - apps/desktop/src/app/accounts.rs
---

# Accounts (`ore_core::account`, `store/accounts.rs`, `settings/accounts`, `app/accounts`)

- **domain** — `Account::edit(AccountEdit)` (Nickname, DisplayName, Aliases, Signature) บอกว่าเปลี่ยนจริงไหม;
  `read_aliases(text)` แยกด้วย `,` `;` หรือขึ้นบรรทัด, ข้าม address ของ account เองและที่ซ้ำ (`same_email`), เก็บ
  ข้อมูลเดิมของ alias ที่ยังอยู่, คืน `Err` พร้อมรายการที่ไม่ใช่ address ตามที่พิมพ์; `listed_aliases(listed)` ทำความสะอาดรายการ
  จาก server แบบเดียวกัน (trim, ข้ามที่ซ้ำและที่ไม่ใช่ mailbox) แต่ลำดับมีความหมาย: อันแรกคือที่เมลใหม่ส่งจาก (`default_sender`, แบบ
  "default" ของ Send mail as ใน Gmail). address ของ account เองจึงอยู่ใน `aliases` ด้วยเมื่อ server บอกอะไรเกี่ยวกับมัน — เมลใหม่ส่งจาก address อื่น
  หรือมันมี Reply-To — ไม่งั้นไม่อยู่ และเป็นที่เมลใหม่ส่งจาก; จะแสดงเฉพาะ address อื่นใช้ `other_senders()`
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
  account มีอยู่ — ไม่งั้นช่องที่ลบหมดเพื่อพิมพ์ใหม่หรือ address ที่พิมพ์ไปครึ่งเดียวจะเป็น "alias ที่เอาออก" และ
  composer ที่เขียนจาก alias นั้นเตือนว่าส่งไม่ได้ทั้งที่ยังพิมพ์ไม่จบ; ที่ไม่ใช่
  address ไม่เก็บเลย คำเตือนแสดงเมื่อออกจากช่องหรือกด Return และหายเมื่อพิมพ์จนทุกรายการเป็น address (account ที่ server list address เอง
  — `Provider::lists_senders` — แสดง Also Send As แบบอ่านอย่างเดียว พร้อมบอกให้เพิ่มหรือ verify ที่ settings ของ provider); Remove… นับ `pending_work` ตอนถาม
  (`Editor::removing`) แล้ว `Dialog` ที่ Cancel เป็น default ตามที่ `Provider::revocation()` บอก: `None` → Remove Account
  (`Removal::Here`), `OnRequest` (Gmail) → + Remove and Revoke Access (`Removal::Revoking`: "Revoking access also signs Ore
  out of … on your other computers."), `ByPerson(page)` (Outlook: ส่วนตัว → account.live.com/consent/Manage, ที่ทำงาน →
  myapps.microsoft.com) → + Remove and Open App Permissions (ลบแบบ `Here` แล้ว `SettingsHost::open_link(page)`: "Ore keeps
  its access to … until you remove Ore from that account’s app permissions, …"); ปิด panel หรือเปลี่ยนหน้า → กลับไปที่รายการ, account ที่หายไป →
  แสดงรายการ
- **app** — `App::remove_account(id, removal, now)`: จำที่ที่ list จะอยู่ต่อ (นับเฉพาะแถวที่อยู่ต่อ + แถวที่เลือก) → `composer::account_removed`
  (ที่เขียนจากมันย้ายไป account ที่เหลือ, ที่เตรียมตอบ/แก้เมลของมันปิด — ดู [Composer](../writing/composer.md)) ก่อนลบจาก store → `settings::forget_style`
  (วิธีเขียนที่[ผู้ช่วย](../app/assistant.md)เรียนจากมัน และการเรียนที่ค้างอยู่) → `CalendarStore::remove_account`
  ทันที (ปฏิทินออกจากไฟล์ใน save เดียวกับเมล และ save นั้นทำให้ disk thread `scrub`) → ลืม secret (`Revoking` →
  `Keys::forget_and_revoke`, ดู [รหัสผ่าน](passwords.md); id อยู่ในรายการ secret ที่ต้องลืมแล้วตั้งแต่ store ลบ) → logo ทั้งหมด → `History::forget`
  การเปลี่ยนที่ไม่เหลืออะไรให้เอาคืน แล้วปิด notice ของมัน → `Arrangement::forget` (ว่า account เคยปิดไว้) → refresh Outbox →
  scope ที่เป็น mailbox ของมันไป All Inboxes ไม่งั้นข้อความของมันที่เปิดอยู่ปิด โดยไม่เปิดอะไรแทน (`Cause::Elsewhere`); body ที่ cache ไว้และผลของเมลที่กำลังส่ง
  ไม่ต้องทำอะไร: id ของเมลและ outbox ไม่เคยใช้ซ้ำ store จึงข้ามผลของ id ที่ไม่รู้จัก
