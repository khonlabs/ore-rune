---
sources:
  - crates/ore-sync/src/graph.rs
  - crates/ore-sync/src/graph/changing.rs
  - crates/ore-sync/src/graph/messages.rs
  - crates/ore-sync/src/graph/drafts.rs
  - crates/ore-sync/src/graph/testing.rs
---

# Outlook ผ่าน Microsoft Graph (`ore_sync::graph`)

เกี่ยวข้อง: [การถาม Microsoft Graph](outlook-api.md), [อ่านเมลจาก Outlook](outlook-reading.md), [ส่งผ่าน Outlook](outlook-sending.md), [สิ่งที่ยังต้องถาม Outlook จริง](outlook-unknowns.md), [Sync ต่อ account](account-sync.md), [Sign in ผ่านเว็บ](../accounts/web-sign-in.md)

- **`graph::GraphSession`** — account บน Outlook.com / Microsoft 365 ผ่าน Microsoft Graph (`GraphAccount::new(http, tokens, timer)` →
  `session()` + `transport()` + `watch()` ที่ใช้ access token และประตูเดียวกัน). ถามอย่างไร รอเมื่อไร และคำตอบแปลว่าอะไร: [การถาม Microsoft Graph](outlook-api.md)
  - เมล (`messages`) — header จาก field ของ Graph (ผู้ส่ง ผู้รับ subject preview, `isRead`/`flag`/`isDraft` → SEEN/FLAGGED/DRAFT)
    + Message-ID / In-Reply-To / References จาก MAPI property ที่ขอพร้อมกัน (และ `List-Unsubscribe`, `0x1045`, ที่บอกว่าเป็นเมล
    bulk ให้เดาหมวด); ตอบแล้ว/ส่งต่อแล้วจาก `PidTagLastVerbExecuted` (ข้างล่าง); Graph ไม่บอกโครง MIME บอกแค่ว่ามีไฟล์
    (`Attachments::Unlisted`) ไฟล์ list เมื่ออ่านทั้งฉบับ; เมลที่มีแต่ไฟล์แบบ inline (Apple Mail ส่ง PDF แบบนี้)
    [`hasAttachments` เป็น false](https://learn.microsoft.com/en-us/graph/api/resources/message) จึงยังไม่มีคลิปและไม่เจอด้วย `has:attachment` จนกว่าจะถูกอ่าน.
    Graph ไม่มี field บอกขนาด จึงขอ `PidTagMessageSize` (`Integer 0x0E08`; Graph ตอบ id เป็น `Integer 0xe08` จึงเทียบด้วยค่า tag: `property::is_same`)
    เป็น `Header::size`: byte ที่ Exchange เก็บ ไฟล์ไม่ได้เป็น base64 จึงน้อยกว่า source ที่ดาวน์โหลดราวหนึ่งในสี่. draft ได้ `changeKey` เป็น mark ของ `Header::version`: Outlook แก้ draft ในที่ id เดิม และ
    [เปลี่ยน changeKey ทุกครั้งที่ item เปลี่ยน](https://learn.microsoft.com/en-us/graph/api/resources/outlookitem) (รวมแค่ flag)
  - draft อ่านทั้งฉบับ (`drafts`) — เมื่ออ่านตาม id (delta บอกว่า draft เปลี่ยน, อ่านกลับ), หลัง upload และก่อนปล่อยสำเนา: body กับชื่อและขนาดของไฟล์ใน batch เดียวกับเมล
    (รายการไฟล์ก็[ตามไปจนครบ](outlook-api.md) ไม่อย่างนั้นไฟล์ที่เพิ่มจากที่อื่นอาจมองไม่เห็นและสำเนานั้นถูกลบ)
    แล้ว version พูดเพิ่มว่า draft *พูดอะไร* (hash ของผู้รับ หัวเรื่อง ข้อความที่ไม่นับรูปแบบและช่องว่าง และไฟล์). `changeKey` อย่างเดียวบอกไม่ได้ว่าใครแก้: flag, การย้าย
    และ Exchange เองก็ขยับมัน. แก้เฉพาะรูปแบบตัวอักษรจึงมองไม่เห็น; ราคาคือหนึ่ง batch ต่อ upload และต่อ draft ที่เปลี่ยน. อ่านกลับหลัง upload ไม่ได้ → ใช้ draft ที่ Outlook ตอบตอนสร้าง
    (`as_saved`) เพราะสำเนาที่ไม่รู้ว่าพูดอะไร ถูกเขียนต่อที่อื่นแล้วจะดูเหมือนของ Ore
  - draft ถูกแก้หลังสร้างเสร็จไหม (`Header::revised`) — [`lastModifiedDateTime` เทียบกับ `createdDateTime`](https://learn.microsoft.com/en-us/graph/api/resources/message) สองเวลาของ Outlook เอง
    จึงไม่ขึ้นกับนาฬิกาของเครื่อง. การสร้างนับว่าเสร็จในหนึ่งนาที (Exchange แตะ draft เองหลังสร้าง: ตัวอย่างในเอกสารห่างกัน 0–3 วินาที) บวกเวลาที่ไฟล์ของฉบับใหญ่ใช้ ที่ 32 KB ต่อวินาที.
    ถามเมื่อไม่มีอะไรให้เทียบเท่านั้น: [สำเนาที่คำตอบหาย](draft-copies.md) และสำเนาที่รู้แค่ชื่อ เพราะการติดธงก็ขยับเวลานี้
  - folder, การอ่าน, watch, survey และการค้น: [อ่านเมลจาก Outlook](outlook-reading.md)
  - เปลี่ยน (`changing`) — flag (`isRead`, `flag`) เป็น PATCH ทีละ batch ก่อน แล้ว `move` ทีละ batch (id เปลี่ยน → ชื่อใหม่). ก่อนย้ายดูว่าเมลอยู่ที่ไหน *ทุกครั้ง*
    ไม่ใช่เฉพาะการลองซ้ำ: `move` ตาม id ดึงเมลมาจากที่ไหนก็ได้ รวมถึง Deleted Items ที่เพิ่งถูกทิ้งจากเครื่องอื่น ซึ่งจะกลับมาบนทุกเครื่องเงียบ ๆ ส่วนราคาคือ request เล็ก ๆ
    ฉบับละหนึ่ง ที่ผู้ใช้ไม่เห็น (local-first) และไม่ต้องขอเมื่อเปลี่ยน flag ด้วย เพราะ
    [PATCH ตอบเมลทั้งฉบับ](https://learn.microsoft.com/en-us/graph/api/message-update)พร้อม `parentFolderId`. อยู่ปลายทางแล้ว → เสร็จ (คำตอบครั้งก่อนหาย), อยู่ที่อื่นนอกจาก
    `Call::from` → `Elsewhere`. Graph ตอบเป็นรายฉบับ
    แต่ละขั้นจึงขอเฉพาะฉบับที่ขั้นก่อนยังไม่ได้คำตอบสุดท้าย และ call ที่ขาดกลางทางบอกได้ว่าทำอะไรไปแล้ว; 404 = เมลไม่อยู่แล้ว (`Gone`) แต่ 404 ของ `move`
    อาจหมายถึง folder ปลายทาง ([เอกสาร](https://learn.microsoft.com/en-us/graph/api/message-move)ไม่บอกว่าตอบอะไรเมื่อขาดอย่างไหน) จึงถามเมลนั้นตาม id: ยังอยู่ → folder
    หายไป (`Refused` แล้ว folder ถูก list ใหม่พร้อมการอ่านกลับ), ไม่อยู่ → `Gone`; ปลายทางเป็น [Archive ที่ account ยังไม่มี](outlook-reading.md) → หาหรือสร้างแล้วขอย้ายใหม่; `Refile::To` ต้องมี folder เดียว, label → `Refused`;
    `DeleteForever` → `permanentDelete`; ซ้ำได้ไม่เกินครั้งเดียว. `LetGo` อ่านสำเนาทั้งฉบับก่อน: ไม่ใช่ draft แล้วหรือพูดอย่างอื่น → `Elsewhere` ไม่ลบ; ยังเป็นของ Ore → `DELETE`
    ธรรมดา ซึ่งยังกู้ได้จาก Recoverable Items เผื่อมีใครเขียนต่อระหว่างอ่านกับลบ. draft ที่เขียนที่นี่ = สร้างใน folder ของ draft จาก source (MIME เป็น base64; Outlook ทำ draft ให้อ่านแล้วและไม่ flag
    (`Provider::flags_kept`) flag จึงขอทีหลังแบบการเปลี่ยนอื่น); ไม่มีคำตอบ → `Unavailable` (ฉบับที่สร้างไปแล้ว sync เจอตาม [Message-ID ของครั้งนั้น](draft-copies.md))
  - อ่านแล้วไม่บอกผู้ส่ง — Exchange [ส่ง read receipt เองเมื่อเมลที่ขอไว้ถูกทำเป็นอ่านแล้ว](https://learn.microsoft.com/en-us/exchange/client-developer/web-service-reference/isreadreceiptrequested)
    โดยไม่ถาม ทั้งที่จะบอกหรือไม่[เป็นเรื่องของผู้ใช้](https://www.rfc-editor.org/rfc/rfc8098#section-2.1). PATCH ที่ทำเป็นอ่านแล้วจึงปิด `isReadReceiptRequested` ไปด้วย:
    [ไม่มีคำขอก็ไม่ส่ง](https://learn.microsoft.com/en-us/office/client-developer/outlook/mapi/imessage-setreadflag). Outlook ไม่ยอมให้ปิด → ทำเป็นอ่านแล้วอย่างเดียว. account แบบอื่นไม่มีอะไรส่งให้เองอยู่แล้ว
  - ตอบแล้ว/ส่งต่อแล้ว — Outlook ไม่มี field ให้ แต่เก็บสิ่งที่ทำกับเมล *ล่าสุด* อย่างเดียวเป็น `Integer 0x1081`
    ([MS-OXOMSG](https://learn.microsoft.com/en-us/openspecs/exchange_server_protocols/ms-oxomsg/87a8b6b8-59a4-4859-9dcd-8b0f36e3d729): 102 ตอบ,
    103 ตอบทุกคน, 104 ส่งต่อ) กับ icon ที่ `0x1080` (261, 262). อ่านพร้อม property อื่นตอน list และอ่านตาม id; delta ขอไม่ได้ จึงไม่พูดถึง. ที่ไม่ได้บอกไม่ใช่ "ไม่ได้ตอบ"
    (`Provider::flags_unsaid`): Ore เพิ่มเครื่องหมายตามที่ Outlook บอกแต่ไม่เอาออก เมลที่ทั้งตอบและส่งต่อจึงมีสองเครื่องหมายที่นี่ แม้ Outlook เหลืออันเดียว.
    เขียนเป็น PATCH ของตัวเองก่อนขั้นอื่น (ขอทั้งสองพร้อมกัน → ตอบ) และการปฏิเสธไม่ถอนอะไร ไม่กันขั้นอื่น: หน้าหนึ่งของ Microsoft ว่า property
    [แก้ได้เฉพาะ draft](https://learn.microsoft.com/en-us/graph/api/message-update) อีกหน้า[ไม่พูดถึงข้อนั้น](https://learn.microsoft.com/en-us/graph/api/singlevaluelegacyextendedproperty-post-singlevalueextendedproperties)
  - ส่ง (`GraphTransport`) และ draft ที่ Ore สร้าง รวมไฟล์ใหญ่: [ส่งผ่าน Outlook](outlook-sending.md)
  - `testing::Graph` (test เท่านั้น) — Outlook ใน memory หลัง `Http` ที่ **ไม่ใจดีกว่าของจริง**: delta ไม่บอกการเปลี่ยนของ field ที่ไม่ได้ขอ, อ่านแล้ว/ยังไม่อ่านมาแค่ `{id, isRead}`,
    เมลที่ออกแล้วกลับมามาแค่ `@removed`, `$search` ให้ id ธรรมดาที่เปลี่ยนเมื่อย้ายไม่ว่าขออะไร, เวลาเป็นวินาทีเต็ม, เมลที่ลบถาวรยังตอบตาม id อยู่ใน folder ที่ไม่มีรายการไหนบอก, batch ปัดส่วนที่เกิน. test ที่ผ่านกับของปลอมที่ใจดี
    เคยซ่อนบัคหกตัว จึงอย่าทำให้มันช่วย. ทำให้ล้มด้วย `fail(Failure::…)`: ทั้ง request หรือเฉพาะฉบับใน batch (`at`), กี่ครั้ง (`times`), และทำไปแล้วแต่คำตอบหาย (`though_done`).
    ที่ Microsoft ไม่บอกว่าเป็นอย่างไรทำได้ทั้งสองทาง (`drop_of_drafts`: header ของ draft ที่ Exchange อาจไม่เก็บ, `keep_properties_of_drafts_only`) และ Ore ต้องถูกทั้งสองทาง. ที่ Microsoft บอกว่าอาจเกิดแต่นาน ๆ ครั้ง เปิดด้วย `answer_sparingly`: หน้าสั้นหรือว่างทั้งที่ยังมีต่อ,
    delta ที่เอ่ยฉบับเดียวซ้ำและพูดรอบก่อนซ้ำ. การสุ่มใน `in_step` และการเดินทุกขั้นของการส่งใช้แบบนี้เสมอ.
    request ทุกอันที่ test ใดก็ตามทำให้เกิด รวมที่อยู่ใน batch ถูกเทียบกับตาราง `testing/documented.rs` ที่ถอดจากหน้า reference: path, permission ที่ `SCOPES` มี, option ของ query,
    ทุก property ที่ขอ, field ใน body และ `Prefer` ของ immutable id (ที่การค้นต้องไม่ขอ). ขออะไรที่ไม่มีหน้าไหนบอก test นั้นล้ม; ถามอย่างใหม่ = อ่านหน้านั้นแล้วเพิ่มแถว
