---
sources:
  - crates/ore-core/src/store/copies.rs
  - crates/ore-core/src/store/conversations.rs
  - crates/ore-core/src/store/listing.rs
---

# สำเนาของข้อความเดียวกันและ list แบบ conversation (`store/copies`, `MailStore::gather`)

เกี่ยวข้อง: [จัดการเมล](triage.md), [Conversation](conversation.md), [ความเร็ว](../tooling/speed.md)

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
  จำนวนข้อความ ไม่อ่าน/ธง/ไฟล์ถ้าอันใดอันหนึ่งเป็น และ label ที่อันใดอันหนึ่งติด. เปิดแถว = อ่านทุก
  ข้อความของ `conversation_at`. selection เก็บ message ที่เลือกจริง (เช่นข้อความที่ผู้ช่วยอ้างถึง) และ
  `message_list::chosen_rows` ให้ `selection::step` เห็นแถวเป็นข้อความที่เลือกของ conversation นั้น — reply ใหม่ที่มาแทนแถว
  จึงไม่ปิด conversation ที่เปิดอยู่; สิ่งที่ pointer ทำกับแถว (⌘-คลิก, face, เมนู, การลาก) ก็แปลงเป็นข้อความที่เลือกนั้นก่อน
  (`as_chosen`) และ `* u/r/s/t` ถามสิ่งที่แถวแสดง (`Gist`). ตัวเลขไม่อ่านของหัว list และ sidebar นับ conversation แบบ Gmail
  (`MailStore::unread_conversations`: `Index` เก็บเมลไม่อ่านของแต่ละ list ไว้ตาม conversation; conversation ที่ถูกเมลใหม่เชื่อมรวมกัน
  ถูกนับใหม่ตอน insert; `SidebarHost::conversations`), notice นับ conversation ("Archived 2 conversations", `notices::Counted`),
  และ `message_list::lists` ให้ `App::scope_showing` เห็นข้อความเก่าของ conversation ใน list (เปิดจาก notification ไม่เปลี่ยน scope).
  ไอคอนของแอปและ Overview ยังนับเป็นข้อความ. แถวไม่อ่าน ติดธง important หรือติด label เมื่อมีฉบับไหนของ conversation ที่อยู่ที่เดียวกับแถวเป็น
  (`ReaderHost::whole_rows`) ปุ่มและคีย์ของแถวจึงกลับสิ่งที่แถวแสดงแบบ Gmail: สิ่งที่*จบ*เครื่องหมาย (Mark as Read, Unflag, Not Important, เอา label ออก)
  ทำกับทุกฉบับ, สิ่งที่*เริ่ม* ทำเท่าที่ Gmail ทำ — Mark as Unread ที่ฉบับใหม่สุดที่มาถึงผู้ใช้ (ไม่ใช่ที่เขาเขียนเองหรือ draft เว้นแต่ไม่มี
  ฉบับอื่น), ธงที่ฉบับใหม่สุด, Important และ label ที่ทุกฉบับยกเว้น draft (`MailStore::reach`). Archive, Move to…, Snooze และ Mute ของแถวพาทั้ง conversation ออกจาก Inbox
  แบบ Gmail (`MailStore::reach` ที่ `App::perform_on_rows` เรียก ทางเดียวของแถว การลาก และปุ่มของ notification (`perform_on_rows_unseen`): ข้อความของแถว
  และฉบับของ conversation นั้นที่ยังอยู่ใน Inbox หรือ snooze ไว้ซึ่งจะกลับมา; Move รวมที่อยู่ใน mailbox ที่ย้ายออกด้วย) — archive จาก Sent
  หรือ label จึงไม่เงียบ, reply ของผู้ใช้ยังอยู่ใน Sent. Trash ทิ้งทั้ง conversation ที่อยู่ที่เดียวกับแถวแบบ Gmail รวม reply ใน Sent (ไม่เหลือ
  แถวใน Sent) ยกเว้น draft ที่ยังเขียนอยู่; Junk ก็ทั้ง conversation ยกเว้นที่ผู้ใช้เขียนเอง. Move to Inbox และ Not Junk พากลับทั้ง
  conversation ที่อยู่ Trash หรือ Junk ด้วยกัน และใน account แบบ label ทุกฉบับที่เก็บไว้แบบ Gmail (จาก folder เฉพาะที่ list แสดง); Inbox
  มีไว้สำหรับที่มาถึงผู้ใช้ ที่ผู้ใช้เขียนเองจึงอยู่ใน Sent หรือ Drafts หรือกลับไปที่นั่น ไม่เข้า Inbox เว้นแต่ส่งถึงตัวเอง (`brought_back`).
  ฉบับที่ Ore ยังไม่มีไปที่เดียวกันเมื่อ server ให้มา (ดู [conversation ที่เหลือจาก server](../sync/rest-of-conversation.md))
