---
sources:
  - crates/ore-core/src/store/strays.rs
  - crates/ore-core/src/store/drafts.rs
  - crates/ore-core/src/remote.rs
---

# สำเนาของ draft บน server (`store/drafts.rs`, `store/strays.rs`)

เกี่ยวข้อง: [Draft ที่เขียนที่อื่น](../writing/drafts-elsewhere.md), [สิ่งที่ server มี](server-copy.md), [สิ่งที่ขอ server](requests.md) (upload และการปล่อยสำเนา), [เขียนเมล: เนื้อหาและ draft](../writing/drafts.md)

draft ที่เขียนที่นี่ถูก upload เป็นสำเนาบน server และ draft บน server ถูกเขียนต่อหรือส่งจากเครื่องอื่นได้. กฎที่ต้องจริงเสมอ: ไม่มีฝั่งไหนของงานที่ผู้ใช้เขียนถูกทิ้งเงียบ ๆ และเมลที่ส่งแล้วไม่กลับมาเป็น draft

## สำเนาไหนเป็นของ draft ไหน (`apply_changes`)

- สำเนาของ draft ที่เขียนที่นี่ (`Header::draft_id` จาก `X-Ore-Draft-ID` และ upload ที่สงสัย, `drafts_copy` → `DraftsCopy`) — ชื่อใหม่ใน Drafts
  ที่เป็นของ draft ของ account นี้: `Of` = เป็นสำเนาของมัน (draft ยังไม่มีสำเนา หรือสำเนาหายในชุดเดียวกัน ขณะ upload ที่ไม่รู้ผลเดินทางอยู่),
  `Stray` = สำเนาที่ upload อาจทิ้งไว้โดย Ore ไม่รู้ชื่อ (ข้างล่าง) → ถูกปล่อย (`LettingGo`) ไม่กลับมาเป็น draft ของเมลที่ส่งหรือทิ้งแล้ว,
  `Apart` = draft ที่เขียนบนเครื่องอื่นหรือแก้ที่อื่น → เป็นเมลของตัวเอง ไม่มีฝั่งไหน
  ถูกลบทิ้ง; ที่ mailbox อื่น (draft ที่ถูกทิ้งลง Trash หรือส่งไปแล้วที่อื่น) เป็นเมลธรรมดา. ระหว่าง upload draft ที่นี่ชนะ: ชื่อที่รู้จักมาอีกครั้งยังเป็นของ
  draft (แสดงแค่ flag และที่ file), สำเนาหาย → ลืมแค่สำเนา (upload ใหม่), `reset` → ลืมสำเนาของ draft ทุกอันแต่ draft อยู่; ไม่มี upload ค้าง
  สำเนาหาย = draft ถูกลบที่อื่น → ออกจากที่นี่ด้วย. server ที่แก้ draft ในที่ (ข้อถัดไป) ต่างไป: ชื่อเดิมไม่ได้แปลว่าฉบับเดิม
- ชื่อที่รู้จักของ draft ที่เขียนที่นี่ถูก list อีกครั้งแต่ไม่ใช่ draft แล้ว (ส่งจากที่อื่น) หรือถูกแก้ที่อื่นหลัง upload ล่าสุด → `Apart`: ฉบับของ server
  เข้าแทน ไม่เหลือ draft ให้ส่งซ้ำ; ที่นี่มี save ที่ server ยังไม่มี → เก็บทั้งสอง: ฉบับของ server เป็นเมลของตัวเอง draft ที่นี่ upload เป็นฉบับใหม่.
  server ส่วนใหญ่ให้ชื่อใหม่ทุกครั้งที่ draft ถูกแก้ ชื่อจึงบอกพอ แต่ Outlook แก้และส่งในที่ชื่อเดิม (`Provider::changes_drafts_in_place`)
- **`DraftVersion`** (`Header::version`; เมลอื่นและ provider อื่นเป็น `None`) บอกว่า draft บน server แบบนั้นเป็นฉบับแก้ครั้งไหน มีสองส่วน: *mark* ของ server
  ที่ขยับทุกครั้งที่อะไรเปลี่ยน แม้แค่ flag, การย้าย หรือสิ่งที่ server ทำเอง และเมื่อถูกอ่านทั้งฉบับ *สิ่งที่มันพูด* (`saying`). "ใครแก้ที่อื่นไหม" ถามจากส่วนหลังเท่านั้น
  (`says_as`; `None` = บอกไม่ได้): ถ้าเชื่อ mark การติดดาวจากมือถือหรือ Exchange แตะเองจะนับเป็นการแก้ แล้ว draft แตกเป็นสองฉบับเอง. ยังบอกไม่ได้ (list ไม่ได้อ่านทั้งฉบับ)
  → เทียบ `Wording` (ผู้รับ หัวเรื่อง ต้นข้อความ) และจำ version ที่อ่านทั้งฉบับไว้ตามเดิม (`version_as_uploaded`) เพื่อถามให้แน่ก่อนลบ ([`LetGo`](requests.md))
  - draft ที่เขียนที่อื่นใช้ mark: พูดเหมือนเดิมแต่ mark ต่าง → `MessageId` เดิม แต่ body และไฟล์ที่เก็บไว้ถูกลืม (`forget_body` → `Changes::forgotten_bodies`)
    และไฟล์กลับไปเป็นตามที่ server บอก เพื่อให้ถูกอ่านใหม่เมื่อเปิด: ที่นี่ที่เดียวที่ body ของ id หนึ่งเปลี่ยนได้. อ่านซ้ำเกินจำเป็นได้ แต่ไม่มีทางแสดงไฟล์เก่า

## สำเนา draft ที่ upload ทิ้งไว้ (`store/strays.rs`)

upload ที่แจกไปแล้วอาจถึง server ไม่ว่าคำตอบจะมาหรือไม่ (connection หลุด, server ล้มหลังเก็บ, Ore ปิด) และ draft อาจถูกส่งหรือทิ้งไป
แล้วเมื่อสำเนานั้นถูก list. `servers.strays` จึงจำ upload *แต่ละครั้ง* (`UploadTry`: account, draft id, Message-ID ที่ครั้งนั้นใช้คนเดียว: `DraftSave::stamp_of_try`)
ตั้งแต่ถูกแจก ลง disk ด้วย (`stray`):

- `Awaited { since }` — กำลังไป: `Saved` บอกชื่อสำเนาแล้ว หรือ `Refused` ว่าไม่มี → ลืม
- `InDoubt { since }` — ไม่เคยได้คำตอบ (`Later`, `lose_answers`, Ore ปิดก่อน): ครั้งถัดไปได้คำตอบก็ยังไม่ลืม เพราะแต่ละครั้งอาจ
  ทิ้งไว้ฉบับหนึ่ง. ลืมเมื่อ Drafts (หรือทั้ง account) ถูกอ่านถึงปัจจุบันหลังจากนั้นหนึ่งชั่วโมง (`settle_strays`, `Syncing::finished` เรียก): ถ้ามี
  สำเนามันถูก list ไปแล้ว. นับจากการอ่านไม่ใช่จากปฏิทินอย่างเดียว — ปิด Ore ไปสองเดือนสำเนาก็ยังถูกจำได้ และตารางไม่โตเพราะทุกแถวจบที่การอ่าน
- เลยจากนั้น สำเนาที่ถือ draft id เดียวกันคือฉบับที่แก้ที่อื่น ไม่ถูกลบ — เหตุที่ไม่จำไว้นาน ๆ เผื่อไว้: ลบงานของผู้ใช้แย่กว่ามี draft ซ้ำ.
  draft ของ Ore เครื่องอื่นไม่มีทางถูกนับเป็นของที่นี่: take up แล้วได้ draft id ใหม่ (`Draft::take_up`) id หนึ่งจึงเป็นของเครื่องเดียว
- รู้จักสำเนาจากอะไร (`strayed`) — server ที่ให้ชื่อใหม่เมื่อ draft เปลี่ยน: draft id. server ที่แก้ในที่ (Outlook): Message-ID ของครั้งที่สงสัยเท่านั้น เพราะ draft id
  ติดอยู่กับสำเนาที่ถูกเขียนต่อที่อื่นซึ่ง Ore ปล่อยไว้แล้วลืมชื่อ (`Elsewhere`) ถ้าดู draft id มันจะถูกลบในฐานะของตกค้างของ upload อื่น; และ Exchange อาจไม่เก็บ draft id เลย
  ([header `X-` ถูกจำเมื่อเมลถูกส่งถึงเท่านั้น](https://learn.microsoft.com/en-us/exchange/client-developer/exchange-web-services/how-to-provision-x-headers-by-using-ews-in-exchange)).
  ถ้า server เปลี่ยน Message-ID ด้วย → เหลือ draft ซ้ำหนึ่งฉบับ ไม่มีอะไรหาย. ที่ยังพลาดได้: สำเนาที่คำตอบหายแล้วถูกเขียนต่อที่อื่นก่อน Ore เห็นมันครั้งแรก ยังนับเป็นของ Ore
