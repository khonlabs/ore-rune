---
sources:
  - crates/ore-sync/src/graph.rs
---

# Outlook ผ่าน Microsoft Graph (`ore_sync::graph`)

เกี่ยวข้อง: [การถาม Microsoft Graph](outlook-api.md), [Sync ต่อ account](account-sync.md), [Sign in ผ่านเว็บ](../accounts/web-sign-in.md)

- **`graph::GraphSession`** — account บน Outlook.com / Microsoft 365 ผ่าน Microsoft Graph (`GraphAccount::new(http, tokens, timer)` →
  `session()` + `transport()` + `watch()` ที่ใช้ access token และประตูเดียวกัน). ถามอย่างไร รอเมื่อไร และคำตอบแปลว่าอะไร: [การถาม Microsoft Graph](outlook-api.md)
  - folder (`folders`) — แต่ละ folder เป็น mailbox ตาม id: role จาก well-known name (inbox, sentitems, drafts, deleteditems,
    junkemail, archive) ที่ขอใน batch เดียวกับ folder ชั้นแรก, ชั้นถัดไปขอจากทุก folder ที่มีลูกทีละชั้น; Outbox และ Sync Issues
    กับที่อยู่ใต้มันไม่นับ; เมลใน folder ที่ไม่ได้ list ไม่ใช่เมลที่ Ore แสดง (`Folders::shows`) จนกว่าจะ list ใหม่ (`mailboxes`)
  - เมล (`messages`) — header จาก field ของ Graph (ผู้ส่ง ผู้รับ subject preview, `isRead`/`flag`/`isDraft` → SEEN/FLAGGED/DRAFT)
    + Message-ID / In-Reply-To / References จาก MAPI property ที่ขอพร้อมกัน (และ `List-Unsubscribe`, `0x1045`, ที่บอกว่าเป็นเมล
    bulk ให้เดาหมวด); ตอบแล้ว/ส่งต่อแล้วจาก `PidTagLastVerbExecuted` (ข้างล่าง); Graph ไม่บอกโครง MIME บอกแค่ว่ามีไฟล์
    (`Attachments::Unlisted`) ไฟล์ list เมื่ออ่านทั้งฉบับ; เมลที่มีแต่ไฟล์แบบ inline (Apple Mail ส่ง PDF แบบนี้)
    [`hasAttachments` เป็น false](https://learn.microsoft.com/en-us/graph/api/resources/message) จึงยังไม่มีคลิปและไม่เจอด้วย `has:attachment` จนกว่าจะถูกอ่าน.
    Graph ไม่มี field บอกขนาด จึงขอ `PidTagMessageSize` (`Integer 0x0E08`; Graph ตอบ id เป็น `Integer 0xe08` จึงเทียบด้วยค่า tag: `property::is_same`)
    เป็น `Header::size`: byte ที่ Exchange เก็บ ไฟล์ไม่ได้เป็น base64 จึงน้อยกว่า source ที่ดาวน์โหลดราวหนึ่งในสี่. draft ได้ `changeKey` เป็น mark ของ `Header::version`: Outlook แก้ draft ในที่ id เดิม และ
    [เปลี่ยน changeKey ทุกครั้งที่ item เปลี่ยน](https://learn.microsoft.com/en-us/graph/api/resources/outlookitem) (รวมแค่ flag)
  - draft อ่านทั้งฉบับ (`drafts`) — เมื่ออ่านตาม id (delta บอกว่า draft เปลี่ยน, อ่านกลับ), หลัง upload และก่อนปล่อยสำเนา: body กับชื่อและขนาดของไฟล์ใน batch เดียวกับเมล
    แล้ว version พูดเพิ่มว่า draft *พูดอะไร* (hash ของผู้รับ หัวเรื่อง ข้อความที่ไม่นับรูปแบบและช่องว่าง และไฟล์). `changeKey` อย่างเดียวบอกไม่ได้ว่าใครแก้: flag, การย้าย
    และ Exchange เองก็ขยับมัน. แก้เฉพาะรูปแบบตัวอักษรจึงมองไม่เห็น; ราคาคือหนึ่ง batch ต่อ upload และต่อ draft ที่เปลี่ยน
  - อ่าน (`reading`) — ทีละ folder (`SyncScope::Mailbox`; `Account` → `Refused`), cursor `graph1:` + JSON (`back` = เวลาของฉบับ
    เก่าสุดที่อ่าน, phase `Listing`/`FirstRound`/`Sweeping`/`Rounds`): ครั้งแรก list ใหม่สุดทีละ 50 จนครบ 200 แล้ว delta รอบแรก
    (ทุกฉบับใน folder: เอาที่มาระหว่าง list เข้า, ตั้ง flag ของที่มี) ตามด้วย sweep ทีละ 100 หาฉบับที่ออกจาก folder ไปโดยไม่เห็น;
    จากนั้น delta ทีละรอบ ทีละหน้า (500): ฉบับที่มีอ่าน flag ใหม่ (draft อ่านทั้งฉบับ: Graph แก้ draft ในที่), ฉบับที่ไม่มีและมาใน
    range ของ folder → list, เก่ากว่า → ปล่อยให้ Load Older, ที่หายจาก folder → หาตาม id: อยู่ folder อื่น (placement; ที่ออกจาก Drafts
    อ่านใหม่ทั้งฉบับ เพราะถูกส่งจากที่อื่นแล้วไม่ใช่ draft) หรือหายไป (`vanished`); รอบที่ Graph ลืมแล้ว (410) → เริ่มรอบแรกใหม่ (id ไม่เคย stale จึงไม่ต้องลืมอะไร); `older` = list ก่อน `back`
    ทีละ 50; `refetch` ตาม id; `source` = `$value`
  - เปลี่ยน (`changing`) — flag (`isRead`, `flag`) เป็น PATCH ทีละ batch ก่อน แล้ว `move` ทีละ batch (id เปลี่ยน → ชื่อใหม่). ก่อนย้ายดูว่าเมลอยู่ที่ไหน *ทุกครั้ง*
    ไม่ใช่เฉพาะการลองซ้ำ: `move` ตาม id ดึงเมลมาจากที่ไหนก็ได้ รวมถึง Deleted Items ที่เพิ่งถูกทิ้งจากเครื่องอื่น ซึ่งจะกลับมาบนทุกเครื่องเงียบ ๆ ส่วนราคาคือ request เล็ก ๆ
    ฉบับละหนึ่ง ที่ผู้ใช้ไม่เห็น (local-first) และไม่ต้องขอเมื่อเปลี่ยน flag ด้วย เพราะ
    [PATCH ตอบเมลทั้งฉบับ](https://learn.microsoft.com/en-us/graph/api/message-update)พร้อม `parentFolderId`. อยู่ปลายทางแล้ว → เสร็จ (คำตอบครั้งก่อนหาย), อยู่ที่อื่นนอกจาก
    `Call::from` → `Elsewhere`. Graph ตอบเป็นรายฉบับ
    แต่ละขั้นจึงขอเฉพาะฉบับที่ขั้นก่อนยังไม่ได้คำตอบสุดท้าย และ call ที่ขาดกลางทางบอกได้ว่าทำอะไรไปแล้ว; 404 = เมลไม่อยู่แล้ว (`Gone`) แต่ 404 ของ `move`
    อาจหมายถึง folder ปลายทาง ([เอกสาร](https://learn.microsoft.com/en-us/graph/api/message-move)ไม่บอกว่าตอบอะไรเมื่อขาดอย่างไหน) จึงถามเมลนั้นตาม id: ยังอยู่ → folder
    หายไป (`Refused` แล้ว folder ถูก list ใหม่พร้อมการอ่านกลับ), ไม่อยู่ → `Gone`; `Refile::To` ต้องมี folder เดียว, label → `Refused`;
    `DeleteForever` → `permanentDelete`; ซ้ำได้ไม่เกินครั้งเดียว. `LetGo` อ่านสำเนาทั้งฉบับก่อน: ไม่ใช่ draft แล้วหรือพูดอย่างอื่น → `Elsewhere` ไม่ลบ; ยังเป็นของ Ore → `DELETE`
    ธรรมดา ซึ่งยังกู้ได้จาก Recoverable Items เผื่อมีใครเขียนต่อระหว่างอ่านกับลบ. draft ที่เขียนที่นี่ = สร้างใน folder ของ draft จาก source (MIME เป็น base64; Outlook ทำ draft ให้อ่านแล้วและไม่ flag
    (`Provider::flags_kept`) flag จึงขอทีหลังแบบการเปลี่ยนอื่น); ไม่มีคำตอบ → `Unavailable` (ฉบับที่สร้างไปแล้ว sync เจอตาม [Message-ID ของครั้งนั้น](server-copy.md))
  - ตอบแล้ว/ส่งต่อแล้ว — Outlook ไม่มี field ให้ แต่เก็บสิ่งที่ทำกับเมล *ล่าสุด* อย่างเดียวเป็น `Integer 0x1081`
    ([MS-OXOMSG](https://learn.microsoft.com/en-us/openspecs/exchange_server_protocols/ms-oxomsg/87a8b6b8-59a4-4859-9dcd-8b0f36e3d729): 102 ตอบ,
    103 ตอบทุกคน, 104 ส่งต่อ) กับ icon ที่ `0x1080` (261, 262). อ่านพร้อม property อื่นตอน list และอ่านตาม id; delta ขอไม่ได้ จึงไม่พูดถึง. ที่ไม่ได้บอกไม่ใช่ "ไม่ได้ตอบ"
    (`Provider::flags_unsaid`): Ore เพิ่มเครื่องหมายตามที่ Outlook บอกแต่ไม่เอาออก เมลที่ทั้งตอบและส่งต่อจึงมีสองเครื่องหมายที่นี่ แม้ Outlook เหลืออันเดียว.
    เขียนเป็น PATCH ของตัวเองก่อนขั้นอื่น (ขอทั้งสองพร้อมกัน → ตอบ) และการปฏิเสธไม่ถอนอะไร ไม่กันขั้นอื่น: หน้าหนึ่งของ Microsoft ว่า property
    [แก้ได้เฉพาะ draft](https://learn.microsoft.com/en-us/graph/api/message-update) อีกหน้า[ไม่พูดถึงข้อนั้น](https://learn.microsoft.com/en-us/graph/api/singlevaluelegacyextendedproperty-post-singlevalueextendedproperties)
  - `GraphTransport` — ส่งสำเนาของผู้ส่ง (`Built::senders_copy`: มี Bcc) ด้วย `sendMail`, Outlook เก็บใน Sent เอง (`file_sent` ไม่มี
    อะไรต้องทำ); request หนึ่งรับไม่เกิน `MOST_INLINE` (3 MB, base64 แล้วราว 4 MB): ข้อความที่ใหญ่กว่า → ลบ draft ที่การลองครั้งก่อน
    ทิ้งไว้ (Message-ID เดียวกันใน Drafts), สร้าง draft จากข้อความที่ไม่มีไฟล์ (`take_files`) และถ้ายังใหญ่เกินก็ไม่มีรูปที่ HTML แสดง
    (`take_pictures`, `cid:` ใน HTML คงเดิม), เพิ่มรูปแล้วไฟล์ทีละชิ้น (`attaching::Part`: รูปไปพร้อม `isInline` + `contentId`; ไม่เกิน
    3 MB ใน request เดียว, ใหญ่กว่า → upload session; ระหว่าง 3 MB กับ `LEAST_UPLOAD` 3 MiB ซึ่งเอกสารของ Outlook ไม่บอกว่านับ
    หน่วยไหน session ถูกปฏิเสธ → ส่งใน request เดียว) แล้ว `send` draft นั้น; ไปไม่ครบ → ลบ draft (`TurnedBack`), `send` ไม่มีคำตอบ →
    `Uncertain`, ไม่มีทั้งไฟล์และรูปแล้วยังใหญ่เกิน → `Refused` โดยไม่ถาม Outlook; ไปแล้วคืน id ของ draft นั้น (immutable id: คงเดิม
    เมื่อ Outlook ย้ายมันไป Sent) เป็นชื่อสำเนา. draft ที่ save ไปทางเดียวกัน
  - **upload session** (`uploading`) — ทีละ 3.75 MiB ตามลำดับ ไป address ของมันเองโดยไม่มี token ของ account. state machine
    `Putting` ⇄ `Asking`: ชิ้นที่ขาด, 408, 5xx หรือ 416 (Outlook มีชิ้นนั้นแล้ว: คำตอบครั้งก่อนหาย) → รอ 1, 4, 16 s แล้ว GET address เดิม
    ถามว่าถึงไหน (`nextExpectedRanges`) และส่งต่อจากตรงนั้น จึงเสียไม่เกินชิ้นเดียว; ได้คืบหน้าเมื่อไหร่เริ่มนับการรอใหม่, ถอยหลังหรือไม่บอก = จบ
    ทุก upload จึงมีจุดจบ. เอกสารของ Outlook ไม่พูดถึง GET นี้ แต่ session ของ OneDrive มี และ SDK ของ Microsoft เอง (.NET, JS) ทำกับของ
    Outlook เหมือนกัน; Outlook เขียนชื่อ field ขึ้นต้นด้วยตัวเล็กหรือใหญ่ก็ได้ และเลขมีหรือไม่มี `-` ก็ได้. 401/403/404 = session หมดอายุ → `Unavailable`
    ลองใหม่ทั้งฉบับทีหลัง. **คำตอบรับชิ้นสุดท้าย (201) เท่านั้นที่แปลว่าไฟล์อยู่ในข้อความ**: คำตอบนั้นหายแล้วถามไม่ได้อีก (session จบ → 404) จึงถือว่าไม่ถึงและ
    ทำข้อความใหม่ ดีกว่าส่งเมลที่ขาดไฟล์
  - ค้น (`searching`) — `SearchQuery` เป็น KQL ใน `$search` (Outlook เรียงใหม่สุดก่อน ไม่เกิน 1,000 ฉบับ): field เป็น property
    (`from:`, `subject:`, `attachment:` …); คำธรรมดาเป็น `(คำ OR recipients:คำ OR attachment:คำ)` เพราะ KQL หาคำที่ไม่บอก property แค่ใน
    [from, subject และ body](https://learn.microsoft.com/graph/search-query-parameter), กลุ่ม OR ในวงเล็บ, ที่ไม่เอาต่อท้ายด้วย `NOT` (ไม่เอาอย่างเดียว → `Refused`), ค่าที่มี
    syntax ของ KQL ใส่ quote (คำในภาษาใดก็ได้ไม่ต้อง); วันที่ขยายข้างละวัน (KQL เป็นวันเต็ม) แล้วตรวจถึงวินาทีที่แต่ละ hit, อ่าน/flag
    ค้นไม่ได้จึงตรวจที่ hit, query ที่มีแค่สองอย่างนั้น → `$filter` + `$orderby`; AllMail ทั้ง account ไม่รวม Junk/Deleted Items,
    Anywhere รวม, Mailboxes ทีละ folder เป็น part ของตัวเอง; เมลใน folder ที่ไม่แสดงไม่ใช่ hit; hit ที่ไม่มีที่นี่ใน range ที่ sync
    อ่าน folder แล้ว (หรือใต้ cursor ที่ session นี้ไม่ได้เขียน) = เมลใหม่ ปล่อยให้ sync; token `graph-search1:` + JSON ของ folder +
    link ของหน้า + จำนวนที่ครอบไปในหน้านั้น
  - `GraphWatch` (`watching`) — Graph บอกการเปลี่ยนด้วยการเรียก address (desktop app ไม่มี) จึงถามเอง: ตอนเริ่มและตาม `Pace` (`ask_on`) อ่าน
    `totalItemCount`/`unreadItemCount` ของทุก folder ที่แสดง (batch ละ 20) → ข่าวของแต่ละ folder ที่ตัวเลขขยับ
    (`SyncScope::Mailbox`); folder ที่หายทำให้ list folder ใหม่ในการถามครั้งถัดไป; หยุดก่อนเริ่ม → ไม่ถามอะไร
  - `testing::Graph` (test เท่านั้น) — Outlook ใน memory หลัง `Http` ที่ **ไม่ใจดีกว่าของจริง**: delta ไม่บอกการเปลี่ยนของ field ที่ไม่ได้ขอ, อ่านแล้ว/ยังไม่อ่านมาแค่ `{id, isRead}`,
    เมลที่ออกแล้วกลับมามาแค่ `@removed`, เวลาเป็นวินาทีเต็ม, เมลที่ลบถาวรยังตอบตาม id อยู่ใน folder ที่ไม่มีรายการไหนบอก, batch ปัดส่วนที่เกิน. test ที่ผ่านกับของปลอมที่ใจดี
    เคยซ่อนบัคห้าตัว จึงอย่าทำให้มันช่วย. ทำให้ล้มด้วย `fail(Failure::…)`: ทั้ง request หรือเฉพาะฉบับใน batch (`at`), กี่ครั้ง (`times`), และทำไปแล้วแต่คำตอบหาย (`though_done`).
    ที่ Microsoft ไม่บอกว่าเป็นอย่างไรทำได้ทั้งสองทาง (`drop_of_drafts`: header ของ draft ที่ Exchange อาจไม่เก็บ, `keep_properties_of_drafts_only`) และ Ore ต้องถูกทั้งสองทาง
