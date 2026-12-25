---
sources:
  - crates/ore-sync/src/graph/folders.rs
  - crates/ore-sync/src/graph/reading.rs
  - crates/ore-sync/src/graph/cursor.rs
  - crates/ore-sync/src/graph/watching.rs
  - crates/ore-sync/src/graph/surveying.rs
  - crates/ore-sync/src/graph/searching.rs
  - crates/ore-sync/src/graph/tests/in_step.rs
---

# อ่านเมลจาก Outlook

เกี่ยวข้อง: [Microsoft Graph](outlook.md), [การถาม Microsoft Graph](outlook-api.md), [สิ่งที่ server มี](server-copy.md), [เมลที่อาจไม่ตรงกับ server](in-doubt.md), [สิ่งที่ยังต้องถาม Outlook จริง](outlook-unknowns.md)

Graph บอกว่าอะไรเปลี่ยนทีละ folder และให้เมลฉบับหนึ่งอยู่ใน folder เดียวภายใต้ id เดิมไม่ว่าย้ายไปไหน. ที่ Ore ผิดมาก่อนเกือบทั้งหมดมาจากการเชื่อว่า delta
บอกมากกว่าที่มันบอกจริง

## delta พูดแค่ไหน

- **entry บอกเฉพาะสิ่งที่มันเอ่ย** — [อย่างน้อยก็ field ที่เปลี่ยน](https://learn.microsoft.com/en-us/graph/delta-query-overview) ไม่ใช่ทั้งฉบับ: อ่านแล้ว/ยังไม่อ่านมาแค่ `{id, isRead}`
  เพราะเป็นเหตุการณ์ของ folder ไม่ใช่ของเมล: Exchange [นับการอ่านแยกจากการเปลี่ยนอื่น](https://learn.microsoft.com/en-us/openspecs/exchange_server_protocols/ms-oxcfxics/bc797c64-6c1b-4a1f-bec8-336bd946c0cb)
  และไม่ขยับ change number ของเมล (`changeKey`). field ที่ไม่มีใน entry คือ *ไม่ได้บอก* ไม่ใช่ "ไม่มี" (`flags_said` → `ChangeSet::changed`): ถ้าอ่านเป็นไม่มี การเปิดเมลบนมือถือจะเอาธงออก
- **ไม่บอกการเปลี่ยนของ field ที่ไม่ได้ขอ** และ link จำ field ที่รอบนั้นเริ่มด้วยไว้ตลอด. รอบของ Drafts จึงขอ `changeKey` ด้วย (`Telling::Drafts`) ไม่งั้น draft ที่เขียนต่อจากที่อื่น
  เงียบไป; cursor จำว่ารอบขออะไรไว้ และรอบที่ขอน้อยกว่าที่ต้องใช้เริ่มใหม่
- **`@removed` ไม่ได้แปลว่าไม่อยู่** — เมลที่ออกจาก folder แล้วกลับมาในรอบเดียวอาจมาเป็น `@removed` อย่างเดียว
- **ตกหล่นได้** — Microsoft [เขียนไว้เอง](https://learn.microsoft.com/en-us/graph/known-issues)ว่าด้วย id แบบไม่เปลี่ยน (ที่ Ore ใช้) เมลที่ย้ายออกแล้วย้ายกลับอาจไม่ถูกบอกเลย

- **พูดซ้ำได้** — ฉบับเดียวมาได้หลายครั้งในรอบเดียว และ[รอบถัดไปพูดเรื่องเดิมอีกได้](https://learn.microsoft.com/en-us/graph/delta-query-overview#replays) จึงต้องอ่านซ้ำแล้วได้ผลเดิม

ดังนั้นรอบหนึ่งถูกเชื่อแค่ flag ของฉบับที่มีอยู่แล้ว ที่เหลือทุกชื่อที่มันเอ่ยถูกถามตาม id (`Reader::look`): อยู่ folder ไหนและเป็นอย่างไร *ตอนนี้*

## อ่าน folder หนึ่ง (`reading`, `cursor`)

- cursor `graph1:` + JSON: `back` (เวลาของฉบับเก่าสุดที่อ่าน), `phase`, `named` (ชื่อที่หน้าล่าสุดเอ่ยแต่ยังไม่ได้ถาม), `telling`. เพิ่ม field ได้อย่างเดียว ให้ของเก่าอ่านเป็นไม่มี:
  cursor ที่อ่านไม่ออกทำให้ list ใหม่ทั้ง folder
- **`Listing`** ใหม่สุดก่อน ทีละ 50 จนครบ `FIRST_READ` (200) → **`FirstRound`** delta รอบแรก ซึ่งบอกว่าทุกฉบับใน folder เป็นอย่างไร: เอาที่มาระหว่าง list เข้า และตั้ง flag ของที่มี → **`Sweeping`**
  ถามทุกฉบับที่ Ore มีใน folder ทีละ 100 หาที่ออกไปโดยไม่เห็น → **`Rounds`** รอบต่อไปทีละหน้า
- ที่ Graph เอ่ยแต่ Ore ไม่มี: มาใน range ของ folder (`Cursor::holds`) → อ่านเข้ามา; เก่ากว่านั้น → *คนย้ายเอง* หรือ *ทั้งกล่องถูกจัด*: หน้าหนึ่งเอ่ยไม่เกิน `BY_HAND` (50) → อ่าน,
  เกินกว่านั้นปล่อยให้ Load Older และ survey. ไม่อย่างนั้นเมลเก่าที่ลากเข้า folder จากมือถือไม่โผล่ที่นี่ หรือการ import แสนฉบับถูกดาวน์โหลดหมด
- **ฉบับเดียวไม่หยุด folder** — ที่ Outlook ไม่ยอมบอก (500, ถูกล็อก) ไปอยู่ใน `left_out` แล้วถูกถามใหม่ตามชื่อทีหลัง ([Doubt](in-doubt.md)) และมาถึง (แจ้งเตือน) ตอนนั้น.
  ในรายการ ฉบับที่ Outlook เล่าไม่ได้ทำให้ทั้งหน้าอ่านไม่ออก (`back`): หน้านั้นถูก list ใหม่เอาแค่ชื่อ แล้วถามทีละฉบับ
- **เมลใหม่ไม่รอของเก่า** (`keep_up`) — รอบแรกของ folder แสนฉบับใช้เวลาหลายนาที ระหว่างนั้นทุก change set ถามหาฉบับใหม่สุดที่ Ore ไม่มีข้าง ๆ แล้วบอก `all_since`;
  ที่เหลือจึงเป็น `Rest::Old` ซึ่งรอให้ folder อื่นให้เมลใหม่ของมันก่อน ([Sync ต่อ account](account-sync.md))
- รอบที่ Graph ลืม (410) หรือไม่ยอมไปต่อ → เริ่มรอบแรกใหม่ ไม่ลืมเมลไหน เพราะ id ไม่เคย stale; รอบแรกที่ไปต่อไม่ได้ซ้ำ ๆ รอ pass ถัดไป ไม่วน
- **รอบที่ Graph ไม่ให้เลย** → `without_a_round`: เมลใหม่สุดที่ Ore ไม่มีเข้ามา พร้อมเหตุผลใน change set เดียวกัน (`ChangeSet::refused`); cursor อยู่ที่เดิม รอบจึงไปต่อจากตรงนั้นใน pass ถัดไปถ้า Graph ยอม.
  ไม่อ่านซ้ำทันทีเพื่อดูว่าเหลืออะไร: draft ของเมลที่กำลังส่งขาดอยู่เสมอเพราะ store ไม่รับ จึงจะวนถาม Graph ไม่หยุด. เกิดกับกล่องที่เต็ม:
  สิ่งที่รอบต้องจำอยู่ในกล่องเอง [delta จึงตอบ 403 `ErrorQuotaExceeded` ได้ทั้งที่อ่านธรรมดายังได้](https://learn.microsoft.com/en-us/graph/api/mailfolder-delta) และเมลอาจยังมาอยู่
- เวลาที่เมลมาละเอียดแค่วินาที: `back` จึงถูก list ซ้ำทั้งวินาทีนั้นแล้วข้ามที่มีอยู่
- **อะไรคือเมลใหม่** — ทุกฉบับที่ลงวันที่หลัง `new_since` ของ folder ไม่ว่ามาทางไหน (`left_at` → `came`). folder ที่ Ore เพิ่งเห็นไม่มีเมลใหม่ในการอ่านครั้งแรก

## folder (`folders`)

- role มาจาก well-known name (inbox, sentitems, drafts, deleteditems, junkemail, archive) ที่ขอใน batch เดียวกับชั้นแรก; ชั้นถัดไปขอจากทุก folder ที่มีลูก. ไม่นับ: Outbox, Sync Issues, dumpster และที่อยู่ใต้มัน
  กับ search folder (มันแสดงเมลที่อยู่ที่อื่น)
- ชื่อที่ Graph ปฏิเสธ (ไม่ใช่แค่ตอบว่าไม่มี) นับว่ากล่องนั้นไม่มี folder ชื่อนั้น: ใช่ว่าทุกกล่องจะมี Sync Issues หรือ Archive และข้อนั้นต้องไม่ทำให้ list folder ไม่ได้ทั้ง account
- **Online Archive ขององค์กรไม่แสดง** — เป็นอีกกล่องหนึ่ง (คนละเรื่องกับ folder Archive) ที่ Graph [ให้อ่านได้แค่ใน beta](https://learn.microsoft.com/en-us/graph/archive-mailbox-mail-api). เมลที่นโยบายขององค์กรย้ายไปที่นั่น
  จึงหายจาก folder ใน Ore เหมือนถูกลบ แต่ยังเปิดได้ใน Outlook
- **folder ที่ถูกลบ** ไปอยู่ใต้ Deleted Items ทั้งก้อน เมลในนั้นจึงถูกทิ้งแล้ว (`within` → `Mailbox::discarded`): ไม่อยู่ใน All Mail, ไม่ถูกค้น, ย้ายเมลเข้าไปไม่ได้ จนกว่า folder ถูกเอากลับ. IMAP เหมือนกัน
- **Archive ที่ยังไม่มี** — กล่องใหม่ไม่มี Archive จนเมลแรกไปถึง Ore จึงเสนอให้เสมอ (id `archive` ซึ่งเป็นชื่อที่ Graph รู้จัก, `is_yet_to_be`) และการย้ายครั้งแรกหา folder ชั้นบนชื่อ "Archive" หรือสร้าง
  (`find_or_make_archive`). ต้องหาก่อนสร้าง: การเก็บสองครั้งก่อน list ใหม่จะสร้างซ้ำแล้วถูกปฏิเสธเพราะชื่อซ้ำ และเทียบชื่อโดยไม่สนตัวพิมพ์ เพราะ Exchange นับ "archive" เป็นชื่อเดียวกัน.
  Archive ตัวจริงถูก list พร้อมชื่อที่ Ore เคยเรียก (`once_called`) จึงเป็น [mailbox เดิม](server-copy.md): เมลที่รอเก็บต่อแถวอยู่ตอนนั้นไม่เด้งกลับ Inbox
- **รายชื่อเดียวทั้ง account** (`Cabinet`) — session ทุกตัวและ watch ใช้ร่วมกัน. เมลใน folder ที่ไม่อยู่ในรายชื่อ → list ใหม่หนึ่งครั้งก่อนสรุปว่าไม่แสดง: อาจเพิ่งถูกสร้าง.
  folder ที่ Graph ไม่ list เลย (ซ่อนอยู่) ถูกจำข้ามการ list (`nowhere`) ไม่งั้น survey ที่เจอเมลใน folder แบบนี้สองที่สลับกันจะ list ทั้งหมดใหม่ทุกฉบับ

## รู้ว่ามีอะไรเปลี่ยน (`watching`)

Graph บอกเองได้ทางเดียวคือเรียก address บนเว็บ ซึ่ง desktop app ไม่มี จึงถามเองตาม `Pace` ครั้งละสองคำถาม ไม่ว่ามีกี่ folder:

- รายชื่อ folder พร้อม `totalItemCount`/`unreadItemCount` — เมลมา ไป หรือถูกอ่าน
- 25 ฉบับที่เปลี่ยนล่าสุดของทั้งกล่อง (`lastModifiedDateTime`) — สิ่งที่ตัวเลขไม่ขยับ: ติดธง, เขียน draft ต่อ, ย้ายสวนกัน

ตัวเลขชุดแรกเทียบกับที่ session list ไว้ (ที่เปลี่ยนก่อน watch เริ่มจึงไม่หาย) และ folder ที่เปลี่ยนถูกบอกซ้ำอีกครั้งในคำถามถัดไป เพราะตัวเลขอาจขยับก่อน delta จะเอ่ยถึงเมล

## survey และการค้น

- **survey** (`surveying`) — `/me/messages` ทั้งกล่องหน้าละ 500 วันละครั้ง ([เมื่อไร](in-the-app.md)) คือสิ่งเดียวที่เห็นการเปลี่ยนที่ delta ไม่เคยบอก และเมลเก่าที่ติดธงจากเครื่องอื่น. มันแค่ชี้ว่าต้องถามฉบับไหนใหม่
- **ค้น** (`searching`) — `SearchQuery` เป็น KQL ใน `$search`. คำธรรมดาเป็น `(คำ OR recipients:คำ OR attachment:คำ)` เพราะ KQL หาคำที่ไม่บอก property แค่ใน
  [from, subject และ body](https://learn.microsoft.com/graph/search-query-parameter); ไม่เอาอย่างเดียว → `Refused`; ค่าที่มี syntax ของ KQL ใส่ quote; วันที่ขยายข้างละวัน (KQL เป็นวันเต็ม) แล้วตรวจถึงวินาทีที่ hit;
  อ่าน/flag ค้นไม่ได้จึงตรวจที่ hit และ query ที่มีแค่สองอย่างนั้นใช้ `$filter`. All Mail ไม่รวมที่ถูกทิ้ง, Mailboxes ค้นทีละ folder เป็น part ของตัวเอง
- **`$search` ไม่มี id ที่ไม่เปลี่ยน** — ขอ immutable id ไปก็ได้[ id ธรรมดากลับมาเงียบ ๆ](https://learn.microsoft.com/en-us/answers/questions/1282123/idtype-immutableid)
  และช่วงหนึ่ง[การค้นถูกปฏิเสธเพราะขอ](https://learn.microsoft.com/en-us/answers/questions/1286551/email-search-issue-with-idtype-immutableid) (`$filter` ไม่เป็น). ถ้าใช้ id นั้นตรง ๆ ผลทุกฉบับดูเหมือนเมลที่ Ore ไม่มี
  และพอถามก็ได้ชื่ออื่นกลับมา การค้นจึงไม่เจออะไรเลย. Ore จึงไม่ขอ (`Api::find`) แล้วแปลง id ทั้งหน้าด้วย [`translateExchangeIds`](https://learn.microsoft.com/en-us/graph/api/user-translateexchangeids)
  ครั้งเดียว (`Api::lasting`) ก่อนใช้ทำอะไรทั้งสิ้น; ที่แปลงไม่ได้เพราะเพิ่งถูกย้ายไม่นับเป็นผล
- **เกินที่ `$search` ให้** — ครั้งหนึ่ง[ให้ไม่เกิน 1,000 ฉบับ เรียงตามเวลาที่ส่ง](https://learn.microsoft.com/en-us/graph/search-query-parameter) และที่ถูกทิ้งหรือที่ Ore คัดออกเอง (อ่านแล้ว, ไม่มี flag)
  ก็นับรวม. list ที่ยาวเกินหน้าเดียวจบลงจึงยังไม่แปลว่าหมด (`Stretch`): ค้นต่อเฉพาะที่ส่งก่อนฉบับสุดท้าย (`sent<วัน`) จนไม่เหลือ. link ของหน้าที่ Graph ลืมระหว่างที่ผู้ใช้ค่อย ๆ เลื่อนก็ไปต่อแบบเดียวกัน.
  ที่ไปต่อไม่ได้เหลืออย่างเดียว: เกินพันฉบับที่ส่งในราวสองวัน
- เมลใหม่ที่การค้นหรือ[การเปิด conversation](rest-of-conversation.md)เจอก่อน sync แสดงได้เลย: sync ของ Outlook บอกทีหลังว่าฉบับไหน*มา* (`came`) จึงยังแจ้งเตือนครั้งเดียว

## พิสูจน์อย่างไร

`graph/tests/in_step.rs` สุ่มลำดับการเปลี่ยนที่ Ore กับที่เครื่องอื่นพร้อมกัน คำตอบมาถึงเมื่อไรก็ได้ แล้วเทียบสองฝั่งเมื่อทุกอย่างนิ่ง หกแบบ: เมลล้วน, folder ถูกสร้าง ทิ้ง เอากลับ, เมลมาทีละหลายสิบ, conversation ที่เปิดข้าง ๆ,
การเปลี่ยนที่ delta ไม่บอก, และ Outlook ที่ล้ม ปัด ลืมรอบ เต็มจนให้รอบไม่ได้ หรือไม่มีกล่องให้เปิดชั่วคราว. รอบที่ผิดบอก seed กับลำดับเหตุการณ์. แก้อะไรในหน้านี้แล้วให้เพิ่มจำนวนรอบชั่วคราว: บัคที่เหลืออยู่ในหนึ่งร้อยรอบแรกมักไม่โผล่
