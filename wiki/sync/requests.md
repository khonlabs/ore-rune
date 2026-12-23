---
sources:
  - crates/ore-core/src/change.rs
  - crates/ore-core/src/request.rs
  - crates/ore-core/src/store/requests.rs
  - crates/ore-core/src/store/thrown_away.rs
---

# สิ่งที่ขอ server (`ore_core::{change, request}`, `store/requests.rs`)

เกี่ยวข้อง: [สิ่งที่ server มี](server-copy.md), [Sync ต่อ account](account-sync.md)

ทำที่นี่แล้วเห็นทันที (local-first); server รู้ทีหลัง. `MailStore::apply(&intent, now)` / `undo(&undo, now)` เปลี่ยนสิ่งที่
แสดงเหมือนเดิม แล้วจดว่าเมลที่ sync มานั้นยังไม่ได้ขอ server — ทุกการเปลี่ยนวิ่งผ่าน `place` ทางเดียว

- **`Change<M>`** — สิ่งที่การเปลี่ยนทำ ไม่ใช่ที่ที่มันทิ้งเมลไว้: flag ที่ set/clear (ตัวอื่นคงเดิม) + `Refile`:
  `To(mailboxes)` สำหรับ folder (เมลอยู่ทีละ folder การย้ายจึงบอกที่ปลายทาง) หรือ `Labels { add, remove }` (label อื่นคงเดิม).
  `Change::between(จาก, ถึง, organization)` / `applied_to(placement)`; `named` แปลงเป็นชื่อบน server ตอนขอ
- **เมลหนึ่งมีอย่างมากสองอย่าง** — `Request { change, stage }` ที่กำลังขอ server (ขอแล้วคือสิ่งที่ขอเป๊ะจนกว่า server ตอบ)
  และการเปลี่ยนที่ *รอ* อยู่หลังมัน ซึ่งไม่เก็บเป็น change แต่คำนวณ: รอ = `between(copy ⊕ request, ที่แสดง)`; store จดแค่
  เวลาที่เปลี่ยนล่าสุด (`waiting_since`). จึงได้ฟรีว่า: undo ภายในเวลา hold → ไม่มี traffic; undo หลังขอแล้ว → ขอเปลี่ยนกลับ;
  หลายการเปลี่ยนต่อเมลเดียว → ขอครั้งเดียว; server เปลี่ยนเองตรงกับที่รอ → ไม่ต้องขอ
- **server เปลี่ยนข้างใต้** (`apply_changes`, คำตอบ, การปฏิเสธ, listing) — คำนวณการเปลี่ยนที่รอจากฐานเดิมก่อน แล้ววางทับ
  ฐานใหม่ (`show_over`): flag ที่ตั้งที่นี่คงอยู่ไม่ว่า server เปลี่ยนตัวอื่นอย่างไร; ปฏิเสธ → ทิ้ง request เมลกลับไปแสดงตาม server
  พร้อมสิ่งที่รอวางทับ (rollback อัตโนมัติ ไม่ต้องเก็บ snapshot); archive ที่ถูกปฏิเสธพาเมลกลับมาใน Inbox จึงจบ snooze และการปิดเสียงที่มากับมัน
  ด้วย (`drop_request`)
- **ถูกทิ้งที่อื่น** (`store/thrown_away.rs`) — server บอกว่าเมลเพิ่งไปอยู่ใน Trash/Junk ขณะที่การเปลี่ยนที่นี่ยังไม่ถูกขอ (รออยู่ หรือเป็น request ที่
  ยัง `Due`): ส่วนที่ file มันตามที่ที่มันเคยอยู่ถูกทิ้ง (label: INBOX ที่จะติด; folder: การย้าย) เมลจึงอยู่ในที่ทิ้ง ไม่ถูกพากลับมา —
  snooze ที่ถึงเวลาตอนเปิด Ore ปลุกเมลก่อนที่ server จะได้บอก; flag และ label อื่นยังไป และการเปลี่ยนที่เอ่ยถึง Trash/Junk เอง (ทิ้งที่นี่,
  เอาออกที่นี่) ยืนตามเดิม. การย้ายที่ออกไปก่อนคำนั้นมาถึงบอก server ด้วยว่าย้าย *จากไหน* (`Call::from`: folder ที่ server บอกล่าสุด) ในที่ที่ชื่อเมลอยู่รอด
  การย้าย (Outlook): อยู่ที่อื่นแล้ว → ไม่ย้าย อ่านกลับมา แล้วกติกาเดียวกันตัดสิน — ถูกทิ้ง → อยู่อย่างนั้น, ถูก file ที่อื่น → ขอย้ายใหม่จากตรงนั้น เพราะสิ่งที่ทำ
  ที่นี่ยืนเหนือที่เหลือ
- **`HOLD` (5 s)** — การเปลี่ยนรอก่อนขอ server พอให้กด Undo ทัน; DeleteForever ไม่รอ (undo ไม่ได้); `end_hold(now)` จบการรอของ
  ทุกการเปลี่ยนและทุก draft ที่รอ upload เท่านี้เมื่อผู้ใช้หันไปจาก Ore หรือปิดมัน (ที่รอลองใหม่รอต่อ; draft ใหญ่รอนานกว่าและมีกติกาของ
  ตัวเอง: [Drafts](../writing/drafts.md))
- **`claim(account, now) -> Vec<Call>`** — สิ่งที่ถึงเวลา: การเปลี่ยนที่พ้น hold และไม่มี request นำหน้า กลายเป็น request;
  request/การลบที่ถึงรอบ; รวมเมลที่ขออย่างเดียวกันที่ try เดียวกันเป็น `Call { account, work, references, from, tries }` เดียว
  (`Work::Change(Change<RemoteMailboxId>)` หรือ `DeleteForever`). แจกครั้งเดียวจนกว่าจะ `answer`. แจกทีละ lot ไม่เกินที่ server ทำได้ในไม่กี่วินาที
  (`Provider::changes_at_once`: 1,000; Outlook 100 เพราะขอทีละฉบับและทำพร้อมกันได้สี่) ที่เหลือยังถึงเวลาอยู่: account มี worker เดียว lot เดียวของทั้งหมด
  จะกันเมลใหม่และสิ่งที่ทำถัดไปไว้หลายนาที และขาดกลางทางแล้วต้องเริ่มใหม่. กลุ่มที่เล็กกว่าไปก่อน และในกลุ่มเดียวกันสิ่งที่ทำล่าสุดไปก่อน
- **`answer(&call, Outcome, now)`** — `Done { renamed }` → ทำลงใน copy (ชื่อใหม่ เช่น IMAP move ด้วย COPYUID; ถ้าคำบอกของ
  server ใต้ชื่อนั้นมาก่อนแล้ว ฉบับนั้นยืนแทนและฉบับที่มาซ้ำออก) | `Later` → ลองใหม่ทีหลัง (15 s เท่าตัวถึง 1 ชม.
  เหมือน outbox, `retry::wait_after`) | `Refused` → ทิ้ง | `Gone` → server ไม่มีเมลนั้นแล้ว: ไปจากที่นี่แบบเดียวกับที่ sync บอกว่า `vanished`
  (`copy_gone`; draft ที่ save ค้างอยู่ upload ใหม่) — จะรอให้ sync บอกไม่ได้: delta ของ folder บอกว่าเมลออกจาก folder *เดิม* ซึ่งที่นี่ย้ายมันออกไปแล้ว.
  `call` ของคำตอบคือส่วนที่ออกมาแบบเดียวกัน เมลหนึ่งได้คำตอบเดียว. คำตอบของสิ่งที่เมลไม่ได้ขออยู่แล้ว (ลบ, แทนที่, try อื่น) ไม่ทำอะไร
- **`Stage`** state machine (`request::step`): `Due { at, tries }` ⇄ `Asked { since, tries }` ด้วย `Tick`, `Later`, `Hurry`
  (`hurry(account, now)` ตอนทางไป server เปิดอีกครั้ง), `Again(now)` (เปลี่ยนอีกครั้งระหว่างรอ: `Due` ที่ถึงก่อน `now + HOLD`
  เลื่อนไปที่นั่น — save ติด ๆ กันจึงไปครั้งเดียว; `Asked` ไม่เปลี่ยน); เปิด Ore ใหม่ `Asked` → `Due` ทันทีเป็น retry (`tries > 1`
  บอก provider ให้ตรวจก่อนทำซ้ำในที่ที่ทำสองครั้งไม่เท่ากับครั้งเดียว)
- **คำตอบที่ไม่มีวันมา** (`store/lost.rs`) — worker ที่หยุดกลางงาน: `lose_answers(account, now)` ให้ทุกอย่างที่ `Asked` ของ account
  (request, การลบ, upload, เมลที่สงสัย) เป็น `Later` — ไม่งั้นมันค้างจนปิด Ore และการเปลี่ยนต่อ ๆ มาของเมลเดียวกันรออยู่หลังมัน
- **ลบถาวร** — เมลออกทันที ชื่อบน server เข้า `doomed` (account + ชื่อ) จน server ลบ: upsert ของชื่อนั้นถูกข้าม (ไม่กลับมา
  ระหว่างรอ), `vanished` = ไม่ต้องลบแล้ว, ย้ายที่ได้ชื่อใหม่ระหว่างนั้น → ลบด้วยชื่อใหม่, ปฏิเสธ → coordinator อ่านเมลนั้น
  จาก server ใหม่. ชื่อหนึ่งเป็นของเมลที่นี่หรือของที่ลบแล้ว ไม่ใช่ทั้งสอง: upload ที่ตอบว่าเก็บไว้ใต้ชื่อที่ถูก `doom` เอาชื่อนั้นคืน (`saved`) และ
  database ที่มีทั้งสองอย่างเปิดได้โดยทิ้งการลบ (`restore_doom`) — ฝั่งที่ผิดได้คือลบน้อยไป ไม่ใช่ลบสำเนาเดียวของ draft. `Deletion`: `Asked(Stage)` → server ทำแล้ว: ลบจริง → ลืม, เก็บไว้ใน Trash ของมันเอง (`Provider::keeps_deleted`:
  Gmail) → `Trashed { since }`: ยังหายไปจากที่นี่ตราบที่มันอยู่ใน Trash (`stays_deleted`; ไม่งั้น sync ถัดไปเอามันกลับมาใน Trash), ถูกหยิบออกจาก
  Trash ที่อื่น → กลับมา, ลืมหลัง `TRASH_KEPT` (45 วัน: Gmail ลบเองที่ 30)
- เมลหายจาก server หรือถูกแทน → สิ่งที่ขออยู่ไปด้วย; mailbox ที่หาย/กลายเป็น role ที่ไม่ file อะไร → request หรือการเปลี่ยนที่รอ
  เสียเฉพาะส่วนที่เอ่ยถึงมัน (`Change::without`; flag และ label อื่นยังไป); undo หลัง mailbox หายคืนเท่าที่ยังคืนได้ (`Change::within`:
  label ที่หายไม่ถูกติดกลับ, folder ที่หาย → เมลอยู่ที่เดิมพร้อม snooze ของมัน) และ `place` ไม่ file เมลใน mailbox ที่ไม่มีอยู่: disk ไม่รับ
  ทั้งชุดที่ save ด้วยกัน; `requests_due(account)` บอกเวลาที่ควรมา claim ครั้งถัดไป; `pending_work` นับสิ่งที่ยังไม่ถึง server
  (Settings ถามก่อนลบ account)
