---
sources:
  - features/reader/src/conversation.rs
  - features/reader/src/card.rs
  - crates/ore-core/src/open_conversation.rs
  - apps/desktop/src/app/choosing.rs
---

# Conversation (`reader/conversation`, `reader/card`)

reader แสดงทั้ง conversation ของเมลที่เปิด เก่าสุดก่อน (`MailStore::conversation`: ไม่รวมสิ่งที่ถูกทิ้ง เว้นแต่ตัวที่เปิดถูกทิ้งด้วย
— เปิดจาก Trash หรือ Junk เห็นทุกฉบับที่อยู่ที่นั่นด้วยกันเหมือนที่แถวนับ พร้อมที่ยังเก็บไว้ — และแต่ละข้อความครั้งเดียว ด้วยสำเนาที่แสดงมัน — ดู [สำเนาของข้อความเดียวกัน](message-copies.md)) ยกเว้น draft ที่กำลังเขียนอยู่ใน
composer (`conversation::messages`, `ReaderHost::written_in` → `WrittenIn::{Reader, Elsewhere}`): autosave file มันเป็นเมลใน
conversation เดียวกัน จึงแสดงที่ composer ที่เดียว ไม่ซ้ำเป็นการ์ด — เว้นแต่มันคือเมลที่เปิดอยู่และเขียนที่มุม. composer ที่รอ
conversation ของมันอยู่โดยไม่มีใครเห็น (เช่นข้อความที่ตอบไปอยู่ใน Trash) ไม่นับว่าเขียนอยู่ที่ไหน: draft แสดงเป็นการ์ดตามปกติ

- **`Fold`** — แต่ละข้อความเป็น `Open` (ตัวที่เปิด: เต็มเสมอ ไม่มีอะไรยุบมัน) | `OpenedUp` | `Closed` (บรรทัดเดียว:
  ผู้ส่ง วันที่ ต้นข้อความ จุด unread และคลิปเมื่อมีไฟล์; [เก็บไว้อย่างที่วาด](../tooling/speed.md#อะไรทำให้เร็ว-และอะไรทำให้ช้าได้อีก)จนสิ่งเหล่านี้เปลี่ยน); `Reader::fold` ตัดสินจาก `opened: HashMap<MessageId, bool>` (สิ่งที่
  คนเลือกเอง) ไม่งั้นเปิดเฉพาะที่ใหม่สำหรับผู้ใช้ (ข้อถัดไป); `reader::shown` (ข้อความที่ไม่ `Closed`) คือ body ที่ app ไปอ่านมา
- **ใหม่สำหรับผู้ใช้ (`OpenConversation`)** — ถามจาก flag อ่านไม่ได้: การเปิด conversation อ่านมันทั้งหมดในทันที, อ่านจากมือถือก็เปลี่ยน flag
  และ Mark as Unread แปลว่าจะกลับมาอ่าน ไม่ใช่ว่ายังไม่เคยเห็น. reader จึงจำว่าแต่ละสำเนาเป็นอะไรสำหรับผู้ใช้ครั้งแรกที่พบ (`Standing`):
  `Known` (อ่านแล้วตอนเปิด) | `New` (ไม่อ่านตอนเปิด หรือเข้ามาแล้วได้เห็น) | `Unseen` (เข้ามาแล้วยังไม่ได้เห็น); `New` กับ `Unseen` แสดงเต็ม และมีจุดใน
  Chat จนออกจาก conversation ไม่ว่า flag จะเปลี่ยนอย่างไร. `step`: `Opened` (เปิด หรือเลือกฉบับที่เปิดอยู่ซ้ำ — อ่านอีกครั้ง) และ
  `Holds { held, seen }` ที่ `App::follow_conversation` ส่งทุก poll หลัง sync
- **เมลที่เข้ามาใน conversation ที่เปิดอยู่** — `Unseen` ถูก mark read เมื่อผู้ใช้เห็น (`App::sees_page`: หน้าต่างมี focus, pane ของหน้าแสดงอยู่,
  ไม่มี Settings, sheet หรือคำถามทับ) ไม่ใช่ก่อนนั้น; เข้ามาตอนไม่อยู่ก็คงไม่อ่านทุกเครื่องจนกลับมา. อ่านเท่าที่การเปิดแถวจะอ่าน
  (`marked_together`) — ใน list แบบรายข้อความ ฉบับที่เข้ามามีแถวของตัวเอง จึงรอให้เปิดแถวนั้น. ที่เคยเห็นแล้วไม่ถูกอ่านซ้ำ
  Mark as Unread จึงอยู่จนผู้ใช้เลือกมันอีกครั้ง; ฉบับเก่าที่ server ให้มาทีหลังอ่านตามกติกาของมันเอง
  (ดู [conversation ที่เหลือจาก server](../sync/rest-of-conversation.md)) ก่อนถึงตรงนี้
- **เปิด/ยุบ** — กด header ของข้อความ (pointer) หรือ chevron ของมัน (`IconButton` ที่ keyboard และ assistive technology ถึง,
  มี `expanded`; ลูกศรหมุนกลับหัวแทนการเปลี่ยนไอคอน); Expand All / Collapse All ใน More (⋯) ของ toolbar และคีย์ `;` / `:` แบบ Gmail
  (`reader::on_key` → `expand_all`, false เมื่อไม่มีอะไรเปลี่ยน)
- **หน้า** — `conversation::page(key, header, said)`: หัวเรื่องขนาด `display::title` (เยื้อง `HEADER_INSET` = 24 pt ตรงกับ
  face ในการ์ดข้างล่าง) และเมื่อมีมากกว่าหนึ่งฉบับ บรรทัดเล็กใต้มัน — face ของทุกคนใน conversation คนละครั้ง ซ้อนกันเป็นกลุ่ม
  (`reader-people`, `face::stack` ไม่เกิน 4) ก่อนจำนวนข้อความ; header ไม่มีปุ่ม สิ่งที่ทำกับ conversation อยู่บน toolbar
  (`reader/toolbar`) ทั้งหมด; การ์ดของข้อความที่เปิดเต็มมีแค่ Reply (หรือ Edit Draft) กับ More (⋮) ที่เหลือ (Reply All,
  Forward, Summarize Message, Translate) อยู่ใต้ More แบบ Gmail; แต่ละข้อความเป็นการ์ดของตัวเองใน pane (`surface::card` ตัวที่เปิด, `surface::tile`
  ตัวที่ยุบ; ห่างขอบ pane 8 pt, เนื้อหาในการ์ดเยื้อง 16 pt); หน้าจบสูงกว่าการ์ด
  สุดท้าย `BAR_ROOM` ให้แถบตอบที่ลอยอยู่ไม่บังท้าย conversation. แชตใช้หน้าเดียวกัน bubble เยื้องเท่าหัวเรื่อง
- **แถบตอบ (`answer::foot`)** — กระจก (`surface::glass`, key `reader-bar`) ลอยกลางท้าย pane (`reader-bar-row` อยู่ตลอด แถบจางเข้า
  และจางออกในนั้น). แถบ, คีย์ r/a/f, menu bar และเมนูของแถวใน list ตอบข้อความเดียวกันเสมอ (`answer::standing_for`): list แบบ conversation → ข้อความ
  สุดท้ายของมันแบบ Gmail ไม่ใช่ฉบับที่เปิด (ฉบับที่ผู้ใช้เพิ่งส่งอยู่ใน Sent, ฉบับที่เพิ่งเข้ามาก็ไม่ใช่ตัวที่เปิด) ไม่นับ draft และเมลที่ server รอส่ง; list แบบ
  รายข้อความ → ข้อความที่เลือก และเมื่อมีข้อความหลังมันอีก แถบบอกวันที่ของมันแบบที่ list เขียน ("Reply to {ชื่อ} (4 Dec)…") เพราะที่อยู่เหนือแถบเป็นฉบับอื่น;
  เปิด draft → draft นั้น. ข้อความอื่นตอบได้จากปุ่มบนการ์ดของมันเอง. แถบแสดง face กับชื่อของคนที่ reply จะไปหาจริง + "Reply to {ชื่อ}…" (`compose::replies_to` กติกาเดียวกับ Reply:
  เมลของตัวเองจึงบอกชื่อผู้รับ ไม่ใช่ตัวเอง; ไม่มีใคร → "Reply…"; `reader-reply-to`: กดทั้งแถบ = เริ่ม reply) แล้ว Forward · Reply All ·
  Reply (`reader-{key}`, ตัวสุดท้ายเป็นหมึก `Contrast` ตรงที่มือไปถึง, tooltip บอกคีย์); draft → "Go on with this draft…"; หลบเมื่อ
  มีคำตอบเขียนอยู่ใต้ conversation หรือ composer ที่มุมทับท้าย pane เดียวกัน (`ReaderHost::covers_foot`) — ปุ่มบนการ์ดและคีย์ยัง
  ตอบได้. แถบของ pane ไม่มีปุ่มตอบ
- **คำตอบใต้ conversation (`ReaderHost::answer_here`)** — reader ถาม app ว่ามีอะไรเขียนอยู่ใต้ conversation ที่เปิดไหม (app ส่ง
  `composer::inline`); มีก็วางต่อจากข้อความสุดท้ายแทนแถบตอบ. viewport ของหน้ามี `scroll_margin(BAR_ROOM)` ให้สิ่งที่มันพาเข้ามา
  เห็น (การ์ดคำตอบตอนเปิด) หยุดเหนือสิ่งที่ลอยทับท้ายหน้า
- **header** — face (`ore_ui::face::Face`: logo ของบริษัทที่ผู้ส่งเขียนมา (ดู [Avatars](avatars.md)) ไม่งั้น initials — `Address::initials`:
  อักษรแรกของคำแรกกับคำสุดท้ายของชื่อ หรือของ address ก่อน `@`/`+`, ข้ามสระหน้าของไทย/ลาว — บนสีของคนนั้นเอง
  (`Scheme::tint_of(email)`: คนเดิมสีเดิมทุกที่ จึงจำผู้ส่งได้ก่อนอ่านชื่อ), ชื่อ, `<address>`, วันที่, แล้ว
  To / Cc / Bcc (รู้เฉพาะเมลที่ส่งจากที่นี่) / Reply-To (เมื่อไม่ใช่ผู้ส่ง) ครบทุก address และเลือก copy ได้
- **เริ่มใหม่ทุกครั้ง** — เมื่อเมลที่เปิดเปลี่ยน app เรียก `Reader::open(arrival)` (หรือ `Reader::leave` เมื่อไม่เหลือเมลเปิด):
  จบคำถามที่ค้าง ลืมการเปิด/ยุบและสิ่งที่ใหม่ (consent รูปจากเว็บยังอยู่) แล้วพบทุกข้อความใหม่; กลับมาที่แท็บหรือเปิด Ore ใหม่ไม่ใช่การเปิด:
  `Place::conversation` (และ `TabKept::met` ใน preferences) ให้ reader รับต่อจากที่ทิ้งไว้ (`Reader::take_up`) ที่เข้ามาระหว่างนั้นเป็น `Unseen`;
  scroll viewport ใช้ key ตามเมลที่เปิด (`reader-{id}`)
  เมลใหม่จึงเป็นหน้าใหม่ที่เริ่มบนสุดเสมอ
- **มาจากด้านที่ list ถือไว้** — `Arrival::between(shown, next, rows)`: เมลที่อยู่ต่ำกว่าเมลที่ reader แสดงก่อนใน list
  (`FromBelow`) ขึ้นมาจากข้างล่างหนึ่งก้าว (`motion::STEP` = `space::XL`) พร้อมจางเข้า, ที่อยู่สูงกว่า (`FromAbove`) ลงมาจาก
  ข้างบน, นอกนั้น (`InPlace`: ไม่มีเมลก่อน, เมลก่อนถูกย้ายออกไปแล้ว เช่น archive) แสดงที่ของมันทันที; หน้าเก่าหายทันทีไม่จาง
  ทับ (`motion::stepping`: `child_exit(Transition::none())` + clip ให้หน้าขยับในกรอบของ reader ไม่ทับแถบของ pane); ปุ่มของ
  reader อยู่บนแถบนั้นจึงอยู่นิ่ง; Reduce Motion ให้ Rune เล่นแค่การจาง. `App::arrive` เรียก `Reader::rest` — หน้าที่
  mount ใหม่เพราะแท็บของมันกลับมาแสดง (Rune เล่น entrance ของลูกที่ mount พร้อมพ่อด้วย) ไม่ขึ้นมาจากข้างล่างซ้ำ
- **เนื้อหาที่ตัด (trimmed content)** — แบบ Gmail: body ของแต่ละข้อความ (`body::view`) แสดงสิ่งที่ผู้ส่งเขียนเอง (`fresh`, ดู [Chat](chat.md))
  แล้ว `widgets::ellipsis_toggle` (key `reader-trimmed-{id}`) อยู่ตรงที่ตัดประวัติที่ quote และ signature ออก; กดแล้วสิ่งที่ตัดขึ้นใต้ pill
  (`reader-trimmed-{id}-content`, `ore-page/src/trimmed.rs`) ตามลำดับในเอกสาร กดอีกครั้งซ่อน. คำลงท้ายใต้ quote อยู่ใต้ทั้งสองตามที่ผู้ส่งเขียน
  ของเหนือ pill จึงไม่ขยับ; เมลที่ไม่มีอะไรตัดแสดงทั้งฉบับไม่มี pill. `Reader::untrimmed` จำต่อข้อความ ใช้ร่วม Thread กับ Chat
  ลืมเมื่อออกจาก conversation (`Reader::open`); Expand All ไม่แตะ. scene `reading-trimmed` / `reading-chat-trimmed`
- **เมลหาย** — เมลที่เปิดหายจาก store ระหว่างเปิด (เช่นถูกลบจากเครื่องอื่น) แสดง "Message unavailable" และ toolbar ว่าง
