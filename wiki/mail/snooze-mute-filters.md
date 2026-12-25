---
sources:
  - crates/ore-core/src/store/snoozing.rs
  - crates/ore-core/src/store/importance.rs
  - crates/ore-core/src/store/muting.rs
  - crates/ore-core/src/filter.rs
  - crates/ore-core/src/unsubscribe.rs
  - apps/desktop/src/app/snoozes.rs
  - apps/desktop/src/app/unsubscribing.rs
---

# Snooze, Important, Mute, Filters, Block และ Unsubscribe

เกี่ยวข้อง: [จัดการเมล](triage.md), [ตั้งเวลาส่ง](../writing/scheduling.md)

- **Snooze (`reader/snoozing`, `Action::Snooze`, `store/snoozing`)** — แบบ Gmail: เมนู Later today (18:00, เมื่ออีก ≥ 1 ชม.) /
  Tomorrow (08:00) / This weekend (เสาร์ 08:00, ไม่แสดงวันเสาร์-อาทิตย์) / Next week (จันทร์ 08:00) จาก `later::Snooze::offered`
  แต่ละอันบอกเวลา. เปิดได้จากปุ่มนาฬิกาบนแถบของ reader, คีย์ `b`, submenu ใน context menu และปุ่มนาฬิกาของแถว
  (`MessageListHost::open_snooze_menu` → `reader::open_snooze_menu`, เมนูเปิดใต้ปุ่ม). Snooze = Archive บน server + เวลาในเครื่อง
  (`MailStore::snoozes`); triage อื่นล้างเวลานั้น และ server บอกว่ามันกลับเข้า Inbox, ถูกทิ้ง หรือ (account แบบ folder) ย้ายจาก Archive ไป folder อื่นแล้ว
  (ทำจากที่อื่น) ก็ล้างเช่นกัน ส่วน label ที่ติดหรือถอดไม่ล้าง (`end_snooze_if_filed`, `end_snooze_if_refiled` ใน `show_server_state`; ปลุกไปก่อนที่ server จะบอก → [ถูกทิ้งที่อื่น](../sync/requests.md) ไม่พากลับมา);
  Archive/Snooze ไม่แตะเมลของผู้ใช้ใน Sent/Drafts เว้นแต่มันอยู่ใน Inbox ด้วยหรือ snooze ออกมาจากที่นั่น เช่นที่ส่งถึงตัวเอง
  (`is_own_outside_inbox`); Undo / ⌘Z คืนทั้งที่และเวลา
  (`Undo::snoozes`; เมลที่ย้ายไปที่อื่นแล้วอยู่ที่เดิม และเวลาก็คงอยู่). เมลที่ snooze อยู่ใน
  `Scope::Snoozed` (sidebar: Snoozed ใต้ Flagged). ถึงเวลา `App::poll_snoozes` เรียก
  `MailStore::wake_snoozed`: กลับ Inbox โดยฉบับใหม่สุดของ conversation ที่กลับมาฉบับเดียวเป็นยังไม่อ่าน (เปิดอยู่ใน Snoozed ก็ปิด
  ไม่เปิดฉบับถัดไปแทน); ปิด Ore ไว้ก็กลับทันทีที่เปิด. คนอื่นเขียนมาใน conversation ที่ snooze (มาถึงใน Inbox: `ore_sync` เรียก
  `wake_answered` หลัง filter และ mute) → ที่เหลือกลับมาทันทีอย่างที่ผู้ใช้ทิ้งไว้ อ่านแล้วก็ยังอ่านแล้ว. กลับมาก่อนเวลาไม่ว่าทางไหน (คำตอบ, ย้ายกลับหรือทิ้ง
  ที่อื่น) snooze ที่รอทำกับ[ฉบับที่เหลือจาก server](../sync/rest-of-conversation.md) ก็จบด้วย (`forget_snoozed`) ไม่งั้นฉบับเก่าที่เพิ่งมาถูกซ่อนไว้ฉบับเดียว. Trash/Junk ไม่มี Snooze
- **Important (`Action::MarkImportant`, `store/importance`, `triage::Command::MarkImportant`)** — แบบ Gmail: เมล important
  เมื่อมี label ที่ role เป็น `MailboxRole::Important` ของ account (`MailStore::importance` → `None` เมื่อ account ไม่มี เช่น IMAP folder);
  แถวในรายการมีตัวบอก (`message-{id}-important`, filled เมื่อ important, โผล่ตอนชี้เมื่อไม่) กดสลับได้ (`RowAct::ToggleImportant`:
  conversation important ถ้ามีฉบับไหน important), reader มีตัวบอกข้างหัวเรื่อง (`reader-important`), คีย์ `+` / `-`, เมนูของแถวและ
  เมนูบาร์. Server รู้เป็น label เปิดปิด; Undo / ⌘Z คืนได้. Demo: Work มี `[Gmail]/Important`
- **Mute (`Action::Mute`, `store/muting`, `triage::Command::Mute`)** — แบบ Gmail: Mute = Archive บน server + mute ในเครื่อง
  ที่เมลแต่ละฉบับ (conversation mute อยู่ถ้ามีฉบับไหน mute: `MailStore::is_muted`; ฉบับที่หายไปส่ง mute ต่อให้ฉบับที่เหลือ: `pass_mute_on` และ draft ที่ส่งแล้วเอาคืนจึงไม่จำ mute ของ conversation ที่มีฉบับอื่น: ผู้ใช้อาจ Unmute ไปแล้วระหว่างนั้น. ที่ยังหายได้: conversation ที่มีฉบับเดียวที่นี่
  และเครื่องอื่นย้ายมันบน IMAP ซึ่งให้ชื่อใหม่ มันมาอย่างเมลใหม่หลังฉบับเดิมหาย); Unmute ล้างทั้ง conversation และไม่ย้ายเมล;
  Undo / ⌘Z คืนทั้งที่และ mute รวมฉบับที่ถูกกันออกจาก Inbox ระหว่างนั้น (`let_muted_in`: ไม่มีฉบับไหนค้าง mute). เมลใหม่ของ conversation ที่ mute ใน Inbox (`ore_sync` เรียก `MailStore::keep_muted_out` หลัง
  `apply_filters`: filter และการ block ทำกับมันก่อนอย่างเมลอื่น) ถูก mute และ archive ทันที ไม่นับเป็นเมลใหม่ (`Applied::arrived`) — ยกเว้นเมลที่ส่งถึงผู้ใช้คนเดียว (To เป็น
  address ของ account อย่างเดียว ไม่มี Cc) ซึ่งเข้า Inbox ตามปกติ และฉบับที่เคยอยู่ที่นี่แล้วซึ่งเครื่องอื่นย้ายกลับมา Inbox (IMAP ให้ชื่อใหม่; `was_here_before`). คีย์ `m`, เมนูของแถว และเมนูบาร์ (Mute / Unmute); หัวเรื่องใน
  reader มีรูประฆังขีดฆ่า (`reader-muted`). Trash/Junk ไม่มี Mute
- **Filters และ Block (`ore_core::filter`, `store/filtering`, `reader/blocking`, `settings/filters`)** — แบบ Gmail ต่อ account:
  `Account::filters` (`Filter { criteria: Criteria, actions: Actions }`) และ `Account::blocked` (address, ไม่สนตัวพิมพ์:
  `Account::blocks` / `blocking`), เปลี่ยนผ่าน `AccountEdit::{Filters, Blocked}` จึงไปดิสก์กับ record ของ account (V24:
  `account.filters` JSON ใน `ore-store/src/filters.rs`, `account.blocked` เป็น list; label เก็บเป็น `MailboxId`).
  `Criteria::query` = คำค้นของ field ต่าง ๆ (From/To/Subject ใส่ field ให้ทุกคำ, Has the words เป็นคำค้นเต็ม, Doesn't have
  ไม่เอาทีละคำ, Has attachment) — ว่างหมด = None (filter ต้องถามอะไรสักอย่าง); `Actions::taken(organization)` เรียง:
  Mark read → Star → label (Labels: `Action::Labels`, Folders: `Action::Move` ซึ่งออกจาก Inbox อยู่แล้ว) → Trash หรือ Archive.
  `ore_sync` เรียก `MailStore::apply_filters` เป็นอย่างแรกกับสิ่งที่ server บอก รวมเมลของ conversation ที่ mute: เฉพาะเมลที่ *มาถึง* (`Applied::arrived`) ใน Inbox — การอ่าน
  ครั้งแรกหรืออ่านย้อนหลังไม่โดน (Gmail ใช้ filter กับเมลใหม่เท่านั้น); ผู้ส่งที่ถูก block → `MarkJunk`, ไม่งั้นรวม action ของทุก
  filter ที่เจอ (ใช้ preview แทน body); action ที่ทำไม่ได้ (label ที่หายไป) ข้าม โดย Settings บอกที่ filter นั้นว่า label หายไปแล้ว; เมลที่ออกจาก Inbox หรือถูกอ่านแล้วไม่นับเป็นเมลใหม่.
  `filter_existing` = "Also apply" กับเมลของ account ที่มีอยู่ (ยกเว้น Trash/Junk) → `Notice::Done`. Reader: เมนู ⋮ ของเมลที่ไม่ใช่
  ของผู้ใช้เอง มี Filter Messages Like This (`ReaderHost::filter_like` → Settings เปิดหน้าของ account พร้อม filter ใหม่
  `Criteria::from(ผู้ส่ง)`, `Settings::new_filter`) และ Block / Unblock "ชื่อ" (`ReaderHost::block_sender` → `Notice::Done`); เมลจาก
  ผู้ที่ถูก block มีแถบเตือน (`reader-blocked-{id}`) พร้อม Unblock และ Move to Junk. Settings → Accounts → account: section Filters
  (แต่ละ filter: คำค้นสรุป + action, Edit / Delete, Create Filter…) และ Blocked Addresses (Unblock); dialog `settings-filter`
  (Find Mail: From, To, Subject, Has the Words, Doesn’t Have, Has attachment; Then: Skip the Inbox, Mark as read, Star it,
  Apply the Label / Move to Folder (folder ที่ถูกทิ้งไปแล้วเสนอเฉพาะใน filter ที่ชี้ไปที่มันอยู่), Delete it; Also apply to matching mail already here) — ปุ่มกดได้เมื่อถามอะไรสักอย่างและทำอะไรสักอย่าง
- **Unsubscribe (`ore_core::Unsubscribe`, `reader/unsubscribing`, `app/unsubscribing`)** — แบบ Gmail: `ore-mime` อ่าน
  `List-Unsubscribe` (+ `List-Unsubscribe-Post`) ลง `Body::unsubscribe`; เลือก One-Click (RFC 8058: https + `List-Unsubscribe=One-Click`)
  → mailto → หน้าเว็บ; รับแค่ link ใน `<…>` ที่เป็น https/mailto (ช่องว่างข้างในไม่ใช่ของ link แต่มาจากการตัดบรรทัด,
  RFC 2369 §2). การ์ดที่เปิดอยู่มีปุ่ม Unsubscribe ข้างชื่อผู้ส่ง → dialog ถามก่อน
  (Cancel เป็น default) → `ReaderHost::unsubscribe_from`: One-Click POST บน worker `ore-unsubscribe` ผ่าน `Outside.http` (ไม่ block UI;
  ได้ → `Notice::Done` "Unsubscribed from X", ไม่ได้ → `Notice::Problem`), mailto → เข้า outbox จาก address ที่เมลถูกส่งถึง
  (`to` แรก, subject/body จาก link หรือ "Unsubscribe"), หน้าเว็บ → `open_link`
