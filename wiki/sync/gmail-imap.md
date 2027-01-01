---
sources:
  - crates/ore-sync/src/imap/gmail.rs
  - crates/ore-sync/src/imap/testing/gmail.rs
---

# Gmail ผ่าน IMAP (`ore_sync::imap::gmail`)

เกี่ยวข้อง: [IMAP](imap.md), [อ่านเมลจาก IMAP](imap-reading.md), [ส่งผ่าน SMTP](smtp-sending.md), [Gmail API](gmail.md), [สิ่งที่ยังต้องถาม Gmail จริง](gmail-unknowns.md), [Sync ต่อ account](account-sync.md)

`GmailImapSession<D: Dial>` คือ session ของ account Gmail ที่ sign in ด้วย app password (`Provider::GmailImap`) อ่านเหมือน Gmail
API: scope เดียว `SyncScope::Account`, `Organization::Labels`, เมลฉบับเดียวต่อข้อความ (ไม่ซ้ำใน Inbox/Important/label) และ
Archive = เอา `\Inbox` ออก. connection กับความหมายของ error เป็นของ [IMAP](imap.md) cursor ของแต่ละ folder กับการ list เป็นของ [การอ่าน](imap-reading.md); server ที่ไม่มี
X-GM-EXT-1 → `Refused` ("isn’t Gmail’s")

- ที่ (`places::Places`) — folder ตาม SPECIAL-USE เท่านั้น (ไม่เดาจากชื่อ: label ชื่อ "Archive" ของผู้ใช้เป็น Custom) +
  `\Important`; folder ที่เก็บเมลจริงคือ All Mail, Trash, Spam (`Folder`) ไม่มี All Mail (ปิด Show in IMAP) → `Refused`
  ที่บอกให้เปิด; label ของเมล → mailbox ที่ file (`filed`: `\Inbox` → INBOX, `\Important`, `\Sent`, `\Draft`, label
  ของผู้ใช้ตามชื่อ folder; `\Starred` เป็น flag; Trash/Spam file ใน folder ของมันเอง); label ที่ไม่รู้จัก → LIST ใหม่ครั้งเดียว
  ยังไม่รู้จักก็จำไว้ว่าซ่อนจาก IMAP (`hidden`) ไม่ถามอีก; mailbox → สิ่งที่พูดกับ Gmail (`said`: label, folder Trash/Spam,
  หรือ `Fixed` ที่ Gmail file เองเช่น Sent/Drafts/All Mail/Starred)
- cursor (`cursor::AccountCursor`) — `gmail-imap2` แล้วบรรทัดละ label ที่ Gmail แสดงตอนที่อ่าน (`label <folder>`) และบรรทัดละ
  folder `<all|trash|spam> <cursor ของ IMAP> <ชื่อ folder>`; folder ที่ชื่อเปลี่ยนหรือ UIDVALIDITY เปลี่ยน → อ่าน folder นั้นใหม่
  (ชื่อเก่า vanished) ที่เหลือคงไว้. เมล file ตามชื่อ label และ Gmail ไม่นับว่าเมลเปลี่ยนเมื่อ label ถูกเปลี่ยนชื่อหรือเปิด Show in
  IMAP กลับ → มี label ที่ไม่เคยเห็น (`see_labels`) = อ่าน flag/label ของทุกฉบับที่มีอีกรอบเดียว ไม่ใช่ reset; cursor `gmail-imap1`
  ยังอ่านได้ ถือว่าไม่เคยเห็น label ไหน. label ที่เปลี่ยนชื่อเป็น mailbox ใหม่ที่นี่ (LIST ไม่มี id ให้รู้ว่าเป็นอันเดิม)
- อ่าน (`reading`) — แต่ละ pass SELECT ทุก folder ใหม่ (HIGHESTMODSEQ ของตอนนี้) และถามครั้งเดียวว่ามีอะไร (`Pass` ตัวเดียวกับ IMAP) แล้ว
  list ครั้งละ folder ละ batch (All Mail ก่อน) พร้อม `X-GM-LABELS X-GM-THRID`; `thread_hint` = X-GM-THRID เป็นเลขฐาน 16 (ตัวเดียวกับ `threadId` ของ
  Gmail API); จบ pass เทียบคำตอบนั้นกับที่ Ore มีสองทางแบบ IMAP (`Pass::recheck`: ที่หายไป → vanished, ที่ cursor ผ่านไปแล้วแต่ Ore ขาด → list, `came` และ `gone` แบบเดียวกัน) แล้วอ่าน
  label/flag ที่เปลี่ยน (CHANGEDSINCE) → `placements` + `flags`; `older` อ่านย้อน folder แรกที่ยังไม่ถึงต้น;
  Trash/Spam ที่ Gmail ไม่ยอมเปิดหรือเปิดไม่ได้ตอนนี้ทั้งที่ connection ยังอยู่ (`Closed`) → อ่านที่เหลือต่อ cursor ของมันคงเดิมและ
  เมลของมันไม่ vanished; All Mail เปิดไม่ได้ = sync ล้ม
- ทั้ง account เป็นอย่างไร (`surveying`) — FETCH `(UID FLAGS X-GM-LABELS)` ของแต่ละ folder เฉพาะที่ Ore อ่านย้อนถึง (`oldest`
  ถึง `next` ครั้งละ 5,000 UID) + ฉบับเก่ากว่านั้นที่มีอยู่แล้วหรือติดดาว: ราวร้อยกว่า byte ต่อฉบับ ไม่ใช่ทั้ง account; `lacking` =
  ที่ควรมีแต่ไม่มี นอกจากที่เจอแล้วรอ list; Gmail ไม่บอกหมวดผ่าน IMAP (`category: None` ไม่ใช่ความต่าง); Trash/Spam ที่
  เปิดไม่ได้ตอนนี้ → เมลของมันอยู่ใน `unsaid` เพราะฉบับที่ไม่ถูกเอ่ยถึงแปลว่าหายไป; All Mail เปิดไม่ได้ = ไม่บอกอะไรเลย
- เปลี่ยน (`changing`) — `Steps::of(work)`: flag, label ที่ใส่/เอาออก, folder ที่ย้ายเข้า (Trash/Spam), ออกจาก Trash/Spam;
  ทีละ folder: label → `uid_store_labels`; เข้า Trash/Spam → MOVE (COPYUID ให้ชื่อใหม่); ออก → MOVE ไป INBOX แล้วหาชื่อใหม่ใน
  All Mail จาก UIDNEXT เดิมด้วย X-GM-MSGID (ไม่ค้น: index ของ Gmail ช้า) แล้วใส่ label ที่ขอ และเอา `\Inbox` ออกถ้าไม่ได้ขอ;
  `DeleteForever` = MOVE ไป Trash แล้วหาด้วย X-GM-MSGID แบบเดียวกันและ EXPUNGE ที่นั่น (ใน Trash/Spam EXPUNGE เลย);
  connection หลุดหลัง MOVE หรือ Gmail ย้ายแล้วแต่ปลายทางยังไม่แสดง (`moving::Underway`): session จำ X-GM-MSGID และ UIDNEXT ของ
  ปลายทางไว้ตั้งแต่ก่อนย้ายจน call เสร็จ ลองซ้ำจึงหาเมลเจอที่ปลายทางแล้วทำต่อจนจบ. ที่ไม่เจอบอกเหตุ (`Astray`): `Unseen` (ย้ายแล้ว
  ยังไม่เคยเห็นที่นั่น) → `Unavailable` ให้ลองใหม่จนครบ `LOOKS` (5) ครั้งแล้วจึง `Refused`; `Left` (เคยเห็นแล้วหายไป) → ลบถาวรคือเสร็จ;
  `Unknown` (เปิด Ore ใหม่ ไม่มีอะไรให้จำ และชื่อเดิมไม่บอกอะไรแล้ว) → `Refused` ไม่ใช่ "ทำแล้ว" ให้ sync ถัดไปบอกว่าเมลอยู่ไหน
- draft (`filing`) — APPEND ลง Drafts แล้วหาชื่อใน All Mail จาก UIDNEXT เดิมด้วย Message-ID; ยังไม่เห็น →
  `Unavailable` และ session จำว่า Gmail รับไปแล้ว (`Filing::Taken`) ครั้งหน้าจึงหาอย่างเดียวไม่ APPEND ซ้ำ; ไม่รู้ว่าถึง Gmail ไหม
  (`Asked`) → หาก่อน ไม่เจอจึง APPEND อีก; session ใหม่มีแต่ SEARCH ของ Gmail ซึ่ง index ตามหลัง
- ค้น (`searching`) — `X-GM-RAW` ด้วยคำค้นแบบ Gmail API (`gmail::query::words`) ใน All Mail (+ Trash/Spam เมื่อค้นทุกที่),
  mailbox ที่เลือก = `X-GM-LABELS` ของมันใน All Mail; conversation = `X-GM-THRID` จาก hint (ไม่มี → Message-ID)
- ส่ง (`GmailImapTransport`) — ผ่าน `smtp.gmail.com` ซึ่ง file ใน Sent เอง ([`Delivery::Kept`](../writing/sending.md)). SMTP ไม่บอกชื่อของสำเนานั้น และถ้าคำตอบหายก็ไม่มีชื่อให้ถาม จึงหาผ่าน IMAP (`find_sent`):
  ทุกฉบับใน All Mail ที่ไม่ใช่ draft และ Message-ID หรือ [`X-Google-Original-Message-ID`](gmail-unknowns.md) ตรง. ไม่หาใต้ label Sent เพราะผู้ใช้ปิด Show in IMAP ของ Sent ได้ และ Gmail ก็ยังเก็บสำเนาไว้:
  Ore จึงไม่บอกด้วยว่า "ไม่มีสำเนา" (`Upshot::Uncopied` มีแต่ account ที่ server ไม่เก็บเอง). ปิด All Mail = บอกไม่ได้ (`Refused`) ไม่ใช่ "ไม่พบ". ไม่พบยังไม่แปลว่าไม่ไปจนครบหลายครั้ง เพราะ index ของ SEARCH ตามหลัง
- watch (`watching`, `GmailImapWatch`) — IDLE บน All Mail (เมลที่เข้าและที่ส่ง) ได้ข่าวทันที แต่ที่นั่น Gmail ไม่บอกถึงเมลที่ลง
  Trash/Spam และบางครั้งไม่บอก flag/label ที่เปลี่ยนที่อื่น จึงถามด้วยบน connection เดียวกันตาม `Pace`: STATUS ของ Trash และ Spam
  แล้ว EXAMINE All Mail ใหม่ (จำนวนเมล, UIDNEXT, HIGHESTMODSEQ) อะไรขยับ = ข่าวของ `SyncScope::Account`; รอทีละ
  [`STRETCH`](imap-watching.md) เพื่อให้ `set_pace` ที่ถี่ขึ้นได้ถามโดยไม่ต่อใหม่. สิ่งที่ IDLE บอกแล้วเป็นข่าวอีกครั้งตอนถาม (ตั้งใจ: อ่านรอบสองเก็บสิ่งที่ Gmail นับ
  ก่อนแสดง); Trash/Spam ที่ปิด Show in IMAP หรือไม่ยอมตอบถูกข้าม, บอกว่าถามถี่ไป (`RateLimited`) = watch จบ รอ full pass ถัดไป

Gmail ใน memory (`TestServer::gmail()`): All Mail/Trash/Spam เก็บเมลพร้อม label, folder ของ label แสดง All Mail ใต้ label นั้น และสิ่งที่
ย้ายหรือ APPEND เข้าไปลง All Mail พร้อม label; FETCH/STORE/SEARCH ของ X-GM-EXT-1; `rename_label` ไม่ขยับ mod-sequence อย่าง Gmail
