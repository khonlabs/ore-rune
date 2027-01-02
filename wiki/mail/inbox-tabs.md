---
sources:
  - crates/ore-core/src/category.rs
  - crates/ore-core/src/store/sorting.rs
  - features/message-list/src/tabs.rs
  - features/reader/src/sorting.rs
---

# แท็บของ Inbox (`ore_core::category`, `store/sorting.rs`, `message-list/tabs`, `reader/sorting`, `settings/general`)

แบบ Gmail: เหนือ list ของ inbox มีแท็บ All (ซ้ายสุด, ค่าเริ่ม) แล้ว Primary, Promotions, Social, Updates, Forums ตามที่เปิดไว้ —
แท็บเป็นมุมมองที่กรองเมลชุดเดิม ไม่ใช่ mailbox: เมลไม่ย้ายไปไหน ทุก scope อื่นและการค้นหาเห็นเมลครบเหมือนเดิม

- **หมวดของเมล** — `Message::category` (`Category`: Primary / Promotions / Social / Updates / Forums) ได้ตอนเมลมาถึง จาก
  `Header::category`: Gmail ใช้ label `CATEGORY_*` ของมันอย่างเดียว ตามเมื่อมันเปลี่ยนด้วย (ดู [Gmail › label](../sync/gmail.md)) ที่อื่น Ore เดา (`Category::guess(from, subject,
  traits)`): เมลที่คนเขียนอยู่ Primary เสมอ ไม่ว่าเขียนอะไร; เฉพาะเมลที่เครื่องหรือ list ส่ง (`Traits` จาก header: `List-*`,
  `Precedence`, `Auto-Submitted`; หรือ local part ของเครื่อง `noreply` `billing` `calendar`…) ไปที่อื่น — domain ของ social
  network → Social, list ที่สมาชิกเขียนถึงกัน → Forums, ใบเสร็จ/การจอง/รหัสผ่าน → Updates (แม้ร้านส่ง), ข้อเสนอหรือ address
  การตลาด → Promotions; server บอกหมวดใหม่ (Gmail) → `upsert` เปลี่ยนตาม
- **ผู้ส่งที่จัดเอง** — `Action::Sort(Category)` (undo ได้, ไม่ขอ server): จัดผู้ส่งของเมลที่เลือกเข้าแท็บนั้นใน
  `Account::sorted` (`SortedSender { email, category }`, ไม่สนตัวพิมพ์) → เมลของคนนั้นใน account นั้น ทั้งที่มีแล้วและที่จะมา
  อยู่แท็บนั้น; จัดเข้าหมวดเดิมไม่เปลี่ยนอะไร; notice "Moved to Promotions"
- **หมวดที่แสดง** — `MailStore::category_of(id)` = ที่ผู้ส่งถูกจัด ไม่งั้นหมวดของเมล (account iCloud: Primary เสมอ ไม่ใช้ที่ Ore เดา,
  `Provider::has_categories`); `tab_of(id, tabs)` พับหมวดที่ปิดอยู่เข้า
  Primary; `in_tab`, `unread_in_tabs(scope, tabs, conversations)` → `TabCounts` (นับ conversation เมื่อรวม conversation)
- **เปิดแท็บไหน (`Tabs`)** — bitset ของหมวดนอก Primary (`Tabs::DEFAULT` = Promotions + Social + Updates, Forums ปิด);
  Primary มีเองเมื่อเปิดอย่างน้อยหนึ่ง; ไม่เปิดเลย → ไม่มีแถบ; Settings › Mail › Inbox Tabs สวิตช์ต่อหมวด
  (`Choice::InboxTabs`, `inbox.tabs` = list ของ `Category::name`)
- **แถบ (`message-list/tabs`)** — แสดงเหนือ list เฉพาะ scope ที่เป็น inbox (All Inboxes หรือ mailbox `MailboxRole::Inbox`) และ
  ไม่ใช่ผลค้นหา; `MessageList::tab: Option<Category>` (None = All) เป็นของทุก inbox, เริ่มที่ All ทุกครั้งที่เปิด Ore;
  `rune_kit::headless::Tabs` (tablist, ←/→) แต่ละแท็บเป็นปุ่มมุมมน (`radius.sm`) ที่มีไอคอนของหมวด, ชื่อเมื่อเลือกหรือลากมาวาง (ไม่งั้นเป็น
  tooltip) และจำนวนที่ยังไม่อ่าน; แคบเกินก็ scroll แนวนอน; แท็บว่างบอก "Promotions is empty"; เลือกแท็บ → หลายแถวที่เลือกเหลือเฉพาะที่แท็บแสดง
  (`keep_to_rows`; ข้อความที่เปิดคงเปิด); scroll จำต่อแท็บ
- **ย้ายเมลข้ามแท็บ** — ลากแถวไปวางบนแท็บหมวด (`takes`) หรือคลิกขวา › Move to Tab ▸ (`reader/sorting`: เฉพาะเมลใน Inbox
  และเมื่อมีแท็บ; หมวดที่ทุกข้อความอยู่มีเครื่องหมายถูก) → `MessageListHost::sort` / `MailIntent` `Sort`
- **ไปหาเมล** — ทุกทาง (notification, แชต) ผ่าน `App::go_to`: ไปที่ scope ก่อน แล้ว `message_list::reveal(host, message)` เลือกแท็บใน
  scope นั้น แถวของมันจึงขึ้นใน list; scope ที่เปิดอยู่ใช้ต่อได้เมื่อ `message_list::lists` บอกว่ามีเมลนั้นหรือแถวของ conversation มันจริง ไม่ใช่แค่ขึ้นเพราะกำลังค้น.
  เมลที่ไม่อยู่ใน list เองแต่ conversation ของมันอยู่ → แท็บที่เปิดค้างไว้อยู่ต่อถ้ามีแถวของ conversation นั้น ไม่งั้นไปแท็บของเมลใหม่สุดของมัน.
  เมลที่เปิดอยู่แล้วถูกเลือกซ้ำ → page ที่ย่อไว้กลับมา
- ยังไม่ทำ: ย้ายแท็บไม่เปลี่ยน label `CATEGORY_*` บน Gmail, ไม่มีหน้าดูหรือลืม
  ผู้ส่งที่จัดไว้, badge ของ sidebar / Dock นับทั้ง inbox
