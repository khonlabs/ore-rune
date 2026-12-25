---
sources:
  - crates/ore-core/src/chat.rs
  - features/reader/src/chat.rs
  - features/reader/src/bubble.rs
  - features/reader/src/transcript.rs
---

# Chat (`ore_core::chat`, `ore_core::document::fresh`, `reader/chat`, `reader/bubble`, `reader/transcript`)

อ่าน conversation ได้สองแบบ (`ConversationView`): **Thread** (ทุกข้อความเต็ม ตาม [Conversation](conversation.md) — ค่าเริ่มต้น) หรือ **Chat**
(bubble ของสิ่งที่แต่ละข้อความพูดเอง) สลับได้ด้วยปุ่มคู่บน toolbar (`reader-view-thread` / `reader-view-chat`, icon `THREAD` /
`CHAT`, อันที่ใช้อยู่ `pressed`) หรือ Read as Thread / Read as Chat ใน More เมื่อปุ่มถูกพับ; ที่เลือกคือ `Choices::conversation_view` (Settings → General → Reading → Default conversation
view ก็ตัวเดียวกัน) host เก็บผ่าน `make_choice` ใน prefs (`reading.conversation-view` = `"thread"`/`"chat"`) จึงเป็นของทุก
conversation ต่อจากนั้นและหลังเปิด Ore ใหม่

- **`fresh(document)`** (core) — สิ่งที่ผู้ส่งเขียนเอง: ตัดประวัติ = quote ที่ปิดท้ายพร้อมบรรทัดนำ ("On … wrote:", บรรทัด
  สั้นที่ลงท้าย `:`/`：` ภาษาใดก็ได้, "On …" ที่ Gmail หักสองบรรทัด) หรือ header ของ Outlook ("From: … Sent: …", "จาก: … ส่ง: …"
  ตามภาษาของโปรแกรมที่ตอบ: `fresh/header.rs`, "-----Original Message-----", "Forwarded message") พร้อมเส้นเหนือมัน (`is_rule`: เส้นที่
  หน้าเมลวาด รวม `<hr>` ที่ Outlook วางไว้ในบรรทัดหรือกล่องของมันเอง หรือเส้นที่พิมพ์ด้วย `_`).
  คำที่ใช้กับเมลอย่างเดียว (Sent, ส่ง, Gesendet) พอเอง แต่ "Date:" คนเขียนเองได้ (บันทึกภายใน, ตั๋วเดินทาง) จึงนับเมื่อบรรทัด
  "From:" มี address เท่านั้น; คำลงท้ายสั้น ๆ ใต้ quote ("พลอย",
  "Thanks,\nNok": ≤ 2 บรรทัด, บรรทัดละ ≤ 40 ตัว ≤ 4 คำ, ไม่จบด้วยประโยคหรือคำถาม) อยู่ต่อ ถ้า quote ที่ปิดท้ายเป็น quote
  เดียวของเมล; quote ที่อยู่ระหว่างคำตอบอยู่ครบ (คือสิ่งที่แต่ละคำตอบตอบ); signature = หลังบรรทัด `--` สุดท้าย หรือย่อหน้า
  "Sent from my …"/"ส่งจาก iPhone …" ที่โทรศัพท์เติมให้. กล่องที่หน้าเมลวาดครอบไม่บังประวัติ: กล่องที่มีแต่ quote นับเป็น quote (quote ที่หน้า
  ออกแบบเอง เช่นมีพื้น อ่านได้เป็น `Frame` ครอบ `Quote`; เส้นข้าง quote ของ Gmail เป็น `Quote` เปล่าตั้งแต่ใน `ore-mime`) และ
  กล่องที่ขึ้นต้นด้วย header เริ่มประวัติที่กล่องนั้น (Outlook วาดเส้นเหนือ header ด้วยขอบบนของกล่อง). ไม่มีวันเหลือว่าง:
  เมลที่เป็นประวัติล้วน (forward เปล่า) แสดงทั้งฉบับ; linear เสมอ.
  สิ่งที่ตัดไม่หาย: `before()` (ที่พูดเหนือส่วนที่ตัด) → `left_out()` (ประวัติและ signature ตามลำดับในเอกสาร เริ่มที่บรรทัดแรกที่มีอะไร;
  ย่อหน้าที่ถูกตัดกลางแบ่งด้วย `Text::before`/`Text::after` พร้อม style และลิงก์) → `after()` (คำลงท้าย); `blocks()` = before + after
- **`rows(store, conversation, zone, order)`** (core) — เรียงตาม `(received, id)` (คงที่เมื่อเวลาเท่ากัน), `NewestFirst`
  (ค่าเริ่มต้น เหมือน list) กลับทั้งแชท; `Row::Day` ทุกครั้งที่วันใน zone ของคนเปลี่ยน (วันตามปฏิทิน ข้าม DST ถูก);
  `Side::of`: `Outgoing` เมื่อ address ใด ๆ ของ account ใดก็ได้ของคน `owns` ผู้ส่ง (draft ด้วย); `leads` = ต้นวัน, คนส่ง
  เปลี่ยน, หรือห่างเกิน `RUN_GAP` (10 นาที) — bubble ที่ leads มีชื่อ (และ face ฝั่งขาเข้า)
- **reader** — `chat::view`: scroll ที่ key ตามเมลที่เปิด (`reader-chat-{id}`) ถือหัว + `virtual_rows` (`reader-chat`, role
  feed) ที่สร้างเฉพาะแถวบนจอ; แถว `Day` เป็น pill กลางจอที่ติดบนสุดขณะ scroll (`virtual_sticky_headers`); bubble ของเมลที่
  เปิดถูก select และ reveal; `rows` cache ใน `Selector` ตาม (เมลที่เปิด, `store.revision`, order, zone).
  `reader::shown` ใน Chat = แถวบนจอ ±`NEAR` (12) จาก `on_visible_rows` (ก่อน layout แรก: รอบเมลที่เปิด) — conversation
  ร้อยกว่าฉบับจึงอ่าน body แค่ที่ใกล้จอ
- **bubble** (`bubble.rs`) — ขาเข้าซ้าย (กรอบ `border_muted`), ของคนเองขวา (พื้น `layer_01`), ฝั่งตรงข้ามเว้น
  `GUTTER`; สถานะ `Unfold`: brief (ไม่มีค่าใน map) → `fresh` และเมื่อยาวเกิน `BRIEF` (1,200 ตัว) แสดง block แรก ๆ + Show
  More (`More`) | `Whole` (To/Cc, ปุ่มตอบ) — กดชื่อผู้ส่ง, chevron (Show Details) หรือ Return เมื่อ bubble เองมี focus (บนลิงก์หรือไฟล์ข้างใน Return เป็นของสิ่งนั้น); เมื่อที่พูดแสดงครบ (`More`/`Whole`
  หรือสั้นพอ) จุดสามจุดอยู่ตรงที่ตัดแบบเดียวกับ Thread (ดู [Conversation](conversation.md)); ↑/↓ ย้าย
  focus ไป bubble ข้าง ๆ (`tx.focus` + `scroll_into_view`); footer: เวลา, จุดของที่ไม่อ่านหรือใหม่สำหรับผู้ใช้ (`OpenConversation`), ธง; ไฟล์เป็น
  tile เดียวกับ thread แต่พับเร็วกว่า (ดู [ไฟล์แนบ](attachments.md)); ไม่มีข้อความและไม่มีไฟล์ → "No text"; body ยังมา/อ่านไม่ได้/ล้ม ใช้
  loader/preview/callout เดียวกับ thread. secondary press เปิดเมนูเดียวกับแถว
  ของ list บนข้อความนั้น (`MessagesMenu { on: Opened::Message }`: Reply/Reply All/Forward, Archive/Junk/Trash/Move to,
  Read/Flag) ปิดท้ายด้วย Copy (`plain(fresh)`); "Star" ของ spec คือ Flag. เมนูของข้อความเดียว (bubble และ ⋮) ทำกับข้อความนั้น
  ข้อความเดียว ไม่ใช่ทั้ง conversation (`Opened::extent` → `Extent::Messages`) เว้นแต่ Mute ซึ่งเป็นของ conversation
- **ปุ่ม More (⋮) ของแต่ละข้อความ** (`menu::more_button`, key `reader-message-{id}-more`) แบบ Gmail — เมนูเดียวกับแถว
  (`MessagesMenu { on: Opened::More, at: None }`, anchor ใต้ปุ่ม) ปิดท้ายด้วย Summarize/Translate, Print (ฉบับเดียว) และ
  Download Message. ทุกเมนูของข้อความมี Forward as Attachment (หลายฉบับได้)
- **ข้อความเป็นไฟล์** (`app/sources.rs`, state machine `Sources`) — Download Message: Save dialog (`<หัวเรื่อง>.eml`, เริ่มที่
  Downloads) → ขอ source จาก server → `files::Event::Put` เขียนทั้งก้อนบน thread ของมันเอง; Forward as Attachment: ขอ
  source ทุกฉบับ → `composer::open_with_files` เปิดข้อความใหม่ (ฉบับเดียวใช้ `Fwd: หัวเรื่อง`, account ของฉบับแรก) ที่แนบ
  แต่ละฉบับเป็น `message/rfc822` ชื่อไม่ซ้ำกัน (`file_name`) โดยไม่มี `Bcc` และเครื่องหมายของ Ore ([Mail format](format.md)); source เดียวกันที่หลายคำขอรอ มาครั้งเดียวให้ทุกคำขอ; ฉบับที่
  ไม่มีบน server หรือ server ให้ไม่ได้ บอกผู้ใช้ทีละฉบับ ที่เหลือยังส่งต่อได้
- **Copy as Markdown / Print All** (`transcript.rs`) — state machine `Transcript { Idle, Gathering { open, wanted } }`
  (`Wanted::{Copy, Print}`) + `step(Event) -> Effect`:
  กดแล้ว `reader::shown` คืนทั้ง conversation ให้ app อ่านทุก body; `reader::poll_transcript` (ใน `App::poll` หลัง
  `refresh_bodies`) copy เมื่อไม่มี body ไหน `Pending` (อ่านไม่ได้ → ใช้ preview), ทิ้งเมื่อเมลที่เปิดเปลี่ยน; อยู่ใน More (⋯)
  ของ toolbar (`reader-copy-markdown`, `reader-print`) ซึ่งเป็น loader ระหว่างรอ. `transcript()` (core): `# หัวเรื่องของฉบับแรก`, แต่ละฉบับเก่าสุดก่อน `**ชื่อ** · วันเวลา`, `markdown(fresh)`,
  `*Attached: …*`, คั่นด้วย `---`; `markdown` เขียน inline style/link ให้ถูก (marker ไม่ครอบช่องว่าง, fence ยาวกว่า backtick
  ใน code, `<href>`), ตาราง pipe, รูปเป็น `[Image: alt]` ไม่ใส่ URL
  - Print All แบบ Gmail (`reader-print` ใน More ของ toolbar, ⌘P, File › Print All…): เมื่อ body ครบ
    `ReaderHost::print(conversation)` → `App::print` ทำ `ore_mime::printout::Printout` (หัวเรื่อง, account, ต่อฉบับ: ผู้ส่ง,
    วันเวลา, To/Cc, preview, ไฟล์แนบ, โหลดรูปจากเว็บไหม) → transfer แบบเปิด (ฉบับที่ยังไม่อยู่ที่นี่ดาวน์โหลดก่อน: ดู
    [ไฟล์แนบ](attachments.md)): disk อ่าน body จริงของทุกฉบับ, `printout::page`
    เขียนหน้า HTML ลง `Opened/print-<id>/<หัวเรื่อง>.html` แล้วให้ระบบเปิดใน browser ซึ่งสั่งพิมพ์เอง. หน้านี้คือเมลจากใครก็ได้
    ที่เปิดนอก Ore จึงป้องกันตัวเองด้วย CSP: script เดียวที่ run คือที่สั่งพิมพ์ (nonce สุ่มต่อครั้ง), ไม่โหลดอะไรจากเว็บ
    ยกเว้นรูปเมื่อผู้ใช้โหลดรูปของทุกฉบับ, ไม่มี form/`<base>`; แต่ละฉบับผ่าน `document::enclosed` (scope `ore-page-{index}`)
    style ของฉบับหนึ่งจึงไม่ถึงอีกฉบับหรือหัวของหน้า, รูปในเมล (`cid:`) ใส่เป็น `data:` เฉพาะชนิดรูป; body ที่ดาวน์โหลดไม่ได้ใช้ preview ใต้เหตุผล
- **แปลภาษา** — ผ่านผู้ช่วย AI บน key ของผู้ใช้ (ดู [ผู้ช่วย AI › แปล](../app/assistant.md)); ไม่มีการแปลอัตโนมัติ: ทุกครั้งคือผู้ใช้กดเอง
