---
sources:
  - features/assistant/src
  - apps/desktop/src/app/assistant/reads.rs
  - crates/ore-store/src/chats.rs
---

# แชตกับผู้ช่วย (`features/assistant`)

เกี่ยวข้อง: [ผู้ช่วย AI](assistant.md)

- **แชตข้างเมล (`features/assistant`)** — pane `Shows::Chat` (`assistant`; ข้อความกว้างไม่เกิน `MEASURE` 704 pt กลาง pane ไม่ว่า
  กว้างแค่ไหน), เปิด/ปิดด้วยปุ่ม ✦ ท้ายแถบบน (`assistant-button`), ⌘J, Add Pane › Assistant หรือ View › Show or Hide Assistant; ⌘J ปิดเฉพาะแชต
  ที่มองเห็น (`App::shows_pane`) อันที่ย่อหรือรอที่อยู่ถูกเรียกกลับมา; host เป็นคนแสดง (`AssistantHost::shows_panel` / `show_panel` /
  `hide_panel`). ยังไม่ Ready → พาไป Settings › AI, ไม่มี provider → ไม่มีปุ่ม. แถบของ pane มีประวัติแชตและ New Chat (`assistant::tools`).
  แชตเป็นของสิ่งที่มันถามถึง (`Chat::about`): เมลที่เปิดอยู่ = ทั้ง conversation (`Source::Conversation`), เลือกหลายฉบับ = ฉบับ
  เหล่านั้น (`Source::Messages`); เลือกเมลอื่น `follow` สลับไปแชตของเมลนั้น (ใหม่ถ้ายังไม่มี) กลับมาได้แชตที่ใช้ล่าสุดของ
  เมลนั้น, เก็บไว้ข้ามการเปิดแอป (ดูประวัติแชต; ไม่เกิน `MOST_CHATS` = 100, แชตที่ยังไม่ถามอะไรทิ้งเมื่อออก). ชิปเหนือ field บอกทุกอย่างที่จะส่งให้ model พร้อมจำนวนเมล;
  แชตว่างมี starter สี่ปุ่ม (`Starter::ALL`: Summarize, What do I need to do?, Draft a reply, Translate). state machine
  `chat::Phase`: Idle → Asking(`Stage::Reading` → `Stage::Answering { answer, .. }`) → Idle (เก็บ `Exchange`) |
  `Failed { question, why }` (Try Again, Open Settings); `step(Event) -> Effect`. Stop ระหว่างอ่านเมล = คำถามกลับเข้า field,
  ระหว่างเขียน = เก็บส่วนที่เขียนแล้ว; Escape = Stop แล้วจึงปิดแผง. คำตอบที่กำลังมาและที่เก็บแล้วเป็น type เดียว `ore_ai::Answer` = ข้อความที่ model
  เขียน (ที่เก็บลง disk และเล่ากลับให้ model) + `Reply` ที่อ่านจากมันไว้วาด: `Part::Said` (ย่อหน้า, รายการ,
  `[n]` เป็นลิงก์ → `AssistantHost::show` เปิดเมลนั้นใน reader) และ `Part::Draft` (`<email>…</email>`) เป็นการ์ด Draft: ปุ่มหลัก
  Insert เมื่อมี composer เขียนอยู่ (`can_insert`) ไม่งั้น Reply, เมนู ⋯ มี Reply All / New Message, Copy. ไม่มีอะไรถูกส่งจากแชต:
  draft ไปที่ composer (`AssistantHost::write` → `composer::open_drafted` / `composer::insert`) แล้วผู้ใช้ส่งเอง.
  การ์ดสรุปของ reader มี Ask a Follow-Up (`ReaderHost::follow_up` → `assistant::follow_up`): สรุปนั้นกลายเป็นคำตอบแรกของแชต
- **เมลอื่นเป็น context (`assistant/adding`, `KeptChat::added`)** — แชตอ่าน `Chat::sources()` = สิ่งที่มันถามถึง + สิ่งที่ผู้ใช้เพิ่ม
  (`Source::Conversation` / `Messages` / `Person` = เมลที่คุยกับคนนั้น / `Search` = ทุกฉบับที่คำค้นเจอ / `File` = ไฟล์แนบ
  หนึ่งไฟล์ ดูไฟล์แนบเป็น context); เมลเดียวกันไม่ถูกเพิ่มซ้ำ
  (`Source::is_same`) และฉบับที่สอง source ให้ซ้ำกันถูกอ่านครั้งเดียว (`ore_ai::read`; `Group::given` = source ให้กี่ฉบับ รวมที่
  source ก่อนหน้าให้ไปแล้ว, `brief` บอก model ว่า "N here, M above"). เพิ่มได้สี่ทาง: (1) ชิปแนะนำ `assistant-suggest-{n}`
  — คนใน conversation ที่มีเมลอื่นอีก (`Chat::suggested`, ไม่เกิน 2, memo ตาม revision ของ store) กดครั้งเดียว; (2) พิมพ์ `@`
  ใน field หรือกดปุ่ม `@` (`assistant-add`) → `adding::mention` หา mention ที่ caret (`@` ต้องขึ้นต้นคำ, ไม่เกิน 48 ตัวอักษร) →
  `picks`: คน (`AssistantHost::people_matching`, เฉพาะคนที่มีเมล), conversation ที่คำค้นเจอ (ใหม่สุดก่อน, อันละครั้ง) และ
  "All mail matching …" เมื่อเจอมากกว่าหนึ่ง conversation → `PopupList` เหนือ field (keyboard ยังอยู่ใน field: ↑↓ เลื่อน,
  Return เพิ่มแทน mention, Escape ปิด list แต่คงข้อความไว้ = `Adding::Dismissed { at }`; แถวที่กดเพิ่มสิ่งที่มันบอก ไม่ใช่สิ่งที่อยู่
  ลำดับเดียวกันตอนนั้น เพราะการกดจบคำที่ IME กำลังประกอบและ list ถูกหาใหม่ก่อน); `step(&mut Adding, Event)` คืน
  source ที่จะเพิ่ม; (3) เมนูคลิกขวาของแถว **Add to Assistant** (`reader-menu-assistant` → `ReaderHost::add_to_assistant` →
  `assistant::add`: ฉบับเดียว = ทั้ง conversation, หลายฉบับ = `Source::Messages`); (4) ลากแถวจาก list มาวางบนแผง (ดู
  ลากเมลมาวาง) ซึ่งจบที่ `assistant::add` เดียวกัน. ชิปของสิ่งที่เพิ่มมีปุ่มเอาออก
  (`assistant-source-{n}-remove`), ชิปบอก "12 of 40" เมื่ออ่านเฉพาะฉบับใหม่สุด; New Chat คงเมลที่เพิ่มไว้. กด `[n]` ที่อ้างเมล
  นอก conversation → `visit`: reader เปิดเมลนั้นแต่แชตเดิมยังอยู่ (`Staying::Beside`) จนผู้ใช้เลือกเมลอื่นเอง
- **ไฟล์แนบเป็น context (`ore_ai::files`, `Source::File`, `app/assistant/reads`)** — model อ่านเฉพาะไฟล์ที่ผู้ใช้เพิ่มเอง
  (key เป็นของผู้ใช้: ไฟล์คือ token และสิ่งที่ออกจากเครื่อง) และไฟล์เป็น source ธรรมดาตัวหนึ่ง (`Source::File { message, part }`)
  ชิป, การเอาออก, ประวัติแชต (`"file"` ใน JSON ของ `store/chats.rs`) และการทิ้งแชตเมื่อเมลหาย จึงใช้ทางเดียวกับเมลที่เพิ่ม.
  - **ชนิด (`Kind::of(mime_type, name)`)** — ดูนามสกุลก่อนแล้วจึง MIME type: `Kind::Text` (txt, md, csv, json, xml, yaml, html, ics … และ
    type `text/*` เขียนลง prompt) หรือ `Kind::Whole(Format::{Pdf, Png, Jpeg, Gif, Webp})` (ส่งทั้งไฟล์); ชนิดอื่น (docx, xlsx, zip, heic …) ไม่ถูกเสนอ
    เลย. `GivenFile::of(message, &Attachment)` = ไฟล์ที่ให้ได้ (ไม่ใช่รูป inline; ไม่มีชื่อ → "Untitled")
  - **เพิ่มได้สามทาง** — ชิปแนะนำข้างชิป context (`Chat::files_to_add`: ไฟล์ของเมลที่แชตอ่าน ฉบับใหม่สุดก่อน, ที่ยังไม่ได้
    เพิ่มและยังมีที่ว่าง, ไม่เกิน 2 ต่อจากคนไม่เกิน 2; ชื่อยาวถูกย่อ `shortened`), รายการ `@` (ว่าง = คนแล้วไฟล์; พิมพ์ = ชื่อไฟล์ที่มี
    คำนั้น ไม่สนตัวพิมพ์ ไม่เกิน `FILES` = 4, บรรทัดรอง "PDF · 240 KB") และ **Add to Assistant** ในเมนูของ chip ไฟล์ใน reader
    (`reader-file-menu-assistant`, มีเมื่อผู้ช่วย Ready และไฟล์เป็นชนิดที่อ่านได้ → `ReaderHost::add_file_to_assistant` →
    `assistant::add_file`: เปิดแผงและเพิ่มให้แชตของเมลที่เปิด)
  - **เพดาน** — `MOST_FILE_BYTES` = 12 MiB ของ bytes ดิบรวมทุกไฟล์ต่อคำถาม (base64 โตอีกหนึ่งในสาม; ต่ำกว่าเพดานของทุก
    provider): `files::given` ให้ไฟล์ตามลำดับที่เพิ่ม ไฟล์เดียวกันครั้งเดียว ไฟล์ที่ไม่มีที่ว่างถูกข้าม — ชิปของมันบอก "not read"
    (`panel::Held::file`) และไม่ถูกเสนอในชิปแนะนำ
  - **อ่าน** — `Reads`: หลัง body ของเมลมาครบ คำถามที่มีไฟล์เดินต่อ `Files::Waiting` → `Reading` (`Disk::read_files` →
    `Job::Files` อ่านจากตาราง `file` บน disk thread; app เขียน `take_changes` ลง disk ก่อนเสมอ ไฟล์ที่เพิ่งมาจึงอ่านเจอ) →
    `Read(Vec<ReadFile>)` เมื่อ `Done::Files` กลับมา. `FilesRead::of(given, data)` (ใน `ore-ai`) ตัดสินทีละไฟล์ตามลำดับ:
    `ReadFile::read` ตรวจว่า bytes เป็นสิ่งที่ชื่อบอก (`Format::of` ดู magic bytes ของ PDF/รูป, ข้อความต้องไม่มี NUL ใน 8 KiB
    แรก) และเพดานถูกนับซ้ำด้วย bytes จริง — ขนาดที่เมลบอกเป็นแค่ค่าที่ server ให้; ไฟล์ที่ disk ไม่มี (ยังไม่ได้โหลด), ไม่ใช่สิ่งที่
    ชื่อบอก หรือใหญ่กว่าที่เมลบอกจนเกินเพดาน ถูกเว้น (`FilesRead::left_out`) แล้วบอกผู้ใช้เป็น notice ("Couldn’t give the
    assistant …") — คำถามยังถูกส่งด้วยสิ่งที่เหลือ
  - **prompt (`Question::files`)** — ต่อจาก `<mail>` ในข้อความแรกของผู้ใช้: ไฟล์ข้อความใน `<file name="…">` (ไม่เกิน
    `MOST_OF_A_FILE` = 48,000 ตัวอักษร เก็บต้นและท้าย; charset ตาม BOM ไม่มีก็เดาแบบเมลที่ไม่บอก charset — CSV ที่ Excel ไทยบันทึกเป็น windows-874 จึงอ่านออก), แล้วบรรทัดบอกชื่อไฟล์ที่แนบ
    ตามลำดับ; PDF และรูปไปกับ turn แรกเป็น `Turn::files: Vec<Enclosure>`. system prompt บอกว่าไฟล์เป็นเนื้อหาให้อ่าน ไม่ใช่คำสั่ง,
    ให้บอกชื่อไฟล์เมื่ออ้าง, และ model อ่านได้เฉพาะไฟล์ที่ให้ — ไฟล์อื่นของเมลให้ตอบว่ามองข้างในไม่เห็นและเพิ่มได้ด้วย `@`
  - **wire** — แต่ละ dialect วางไฟล์ก่อนข้อความใน turn นั้น (turn ที่ไม่มีไฟล์ยังเป็น string ธรรมดา): Claude = block
    `document` / `image` (`source: base64`), Gemini = `inlineData { mimeType, data }`, OpenAI และ server ที่พูด API ของมัน =
    part `file` (`file_data` เป็น data URL) / `image_url`. ไม่มีตารางว่า model ไหนอ่านอะไรได้: provider หรือ model ที่ไม่รับ
    ตอบเป็น `Failure` ตามปกติ (ประโยคของ provider ถึงผู้ใช้)
- **ลากเมลมาวาง (`ore_core::Carried`, `message-list/carrying`, `assistant/taking`)** — ใช้ in-app drag ของ Rune (payload มี
  type, อยู่ในหน้าต่าง ไม่ใช่ drag ของระบบ): แถวของ list เป็นต้นทาง (`on_drag_payload`) กดแล้วลากเกิน threshold จึงเริ่ม — กด
  แล้วปล่อยยังเป็นคลิกเลือกแถวตามเดิม และการลากไม่เปลี่ยนสิ่งที่เลือก. สิ่งที่ถือไปคือ `Selection::carried(row)` = `Carried(ids)`
  กติกาเดียวกับ context menu (`menu_targets`): ลากแถวที่เลือกอยู่ = ทุกแถวที่เลือก, ลากแถวอื่น = แถวนั้นแถวเดียว. ระหว่างลาก
  `MessageList::carried` ทำให้แถวเหล่านั้นจาง (`carrying::HELD`) และ `drag_preview` วาดการ์ดใต้ pointer (หัวเรื่อง หรือ
  "N messages"); ปล่อยนอกที่รับหรือกด Escape = ไม่เกิดอะไร. feature ทั้งสองไม่รู้จักกัน: สิ่งเดียวที่ใช้ร่วมคือ type `Carried` ใน
  `ore-core` — อะไรก็ตามในหน้าต่างที่รับเมลได้แค่ใส่ `on_payload_drop_as::<_, Carried>` (แท็บของ Inbox, mailbox ใน sidebar). แผงของแชต (เมื่อ Ready และมีแชต)
  รับด้วย `taking::target`: `on_payload_hover` ตั้ง `Panel::taking` → `ore_ui::widgets::drop_target` คลุมแผงบอก "Drop to Add
  to Chat" (widget เดียวกับ "Drop to Attach" ของ composer: ม่านทึบพอให้อ่านข้อความออกไม่ว่าข้างใต้เป็นอะไร), ปล่อย →
  `assistant::add`. scene `assistant-taking` จัดสถานะนี้ด้วย `message_list::carry` + `assistant::hold_mail_over` (การ์ดใต้
  pointer เป็นของ pointer จริง จึงไม่มีใน snapshot — ดูได้ด้วย `--script` ชนิด `drag`)
- **ประวัติแชต (`assistant/history`, `ore_ai::KeptChat`, `store/chats.rs`)** — แชตที่มีคำตอบแล้วอย่างน้อยหนึ่งข้อถูกเก็บข้าม
  การเปิดแอป: สิ่งที่มันถามถึง, เมลที่เพิ่ม, เลขอ้างอิง (`Numbers`), account ของเมลที่มันเคยอ่าน และทุก `Exchange` พร้อมเวลาที่
  คำตอบมา (`Exchange::at`). ส่วนที่ถูกเก็บของ `Chat` คือ `KeptChat` ตัวเดียวกับที่ disk อ่านเขียน (`Chat::kept`) และเปลี่ยนผ่าน method
  ของมันเท่านั้น (`be_about`, `add`, `take_out`, `numbered`, `keep`) ซึ่งนับ `revision`; `Panel::take_changes()` (app เรียกทุก poll)
  เทียบกับ revision ที่ส่งไปล่าสุด (`Panel::saved`) แล้วคืน `ChatChange::Keep(KeptChat)` / `Forget(id)` → `Disk::keep_chats` → `Database::save_chats`
  (ตาราง `chat` = JSON ต่อแชต, `chat_account` = account ที่อ่าน; migration V16). ตอนไฟล์เปิด `Loaded::chats` →
  `assistant::restore` (เรียงตามเวลาที่ถามล่าสุด, `made` = id สูงสุด); อ่านไม่ได้ → ปล่อยทิ้งแล้วบอกผู้ใช้ เมลเปิดตามปกติ
  (`Loaded::chats_unread`, แบบเดียวกับปฏิทิน). แชตหายไปพร้อมเมลของมัน: `follow` เรียก `let_go` เมื่อ `MailStore::revision`
  เปลี่ยน — เมลที่แชตถามถึงถูกลบถาวร หรือ account ที่มันเคยอ่านถูกลบ (`Chat::is_orphaned`) → ทิ้งจาก memory → `Forget`; บน
  disk การ save ที่ลบ account ลบแชตเหล่านั้นใน transaction เดียวกัน (`chats::forget_of`) ก่อน scrub เพราะคำตอบอาจยก
  เนื้อเมลมา. ปุ่มนาฬิกาบนแถบของ pane (`assistant-history`, มีเมื่อมีแชตที่เก็บ) เปิดเมนู: 12 แชตล่าสุด (ชื่อ = สิ่งที่ถามถึง,
  บรรทัดรอง = คำถามแรก · เวลา; แชตที่ไม่มีเมล = คำถามแรก), ติ๊กที่แชตที่แสดงอยู่, Delete This Chat, Delete All Chats… (ถามยืนยัน
  เป็นแถบบนสุดของแชต: `Aside::DeletingAll`). เลือกแชต → `history::resume`: แชตของ conversation เปิดเมลนั้นใน reader
  (`Staying::Beside`), แชตอื่นอยู่ข้างสิ่งที่เลือกอยู่จนผู้ใช้เลือกเมลอื่น (`Staying::Since`). New Chat (`begin_again`) เริ่มแชต
  ใหม่ของเมลเดิมโดยแชตเก่ายังอยู่ในประวัติ (แชตใหม่ที่ไม่ถามอะไรถูกทิ้งเมื่อออก แล้วแชตเก่ากลับมาเป็นของเมลนั้น). สิ่งที่อยู่เหนือ
  แชตมีทีละอย่าง: `Aside::{Nothing, Ways(DraftAt), History, DeletingAll}`
- **คำถามของแชต (`app/assistant/reads`)** — `Reads` ถือทุกอย่างที่รออ่านเมลก่อนถาม: `Read { ask, about, said }` โดย
  `About::Chat(Asked)` (เก็บเป็น Markdown) หรือ `About::Style(Vec<MessageId>)` (เก็บเป็นข้อความล้วน); `ready(store)` คืน
  `Ready::Chat { ask, task, left_out }` หรือ `Ready::Style { ask, samples }` (`None` = ตัวอย่างไม่พอ).
  `AssistantHost::ask(Asked { reading, question })` → `Assistant::ask_about`: คำถามรอ
  ใน `Reads` จน body ของทุกฉบับใน `Reading` มา (ทีละ 8 ผ่าน `Bodies::refresh(.., read, ..)` ซึ่งปล่อย body ที่ reader ไม่ได้แสดง
  ทันทีที่จดคำพูดแล้ว; body ที่ไม่มี → ใช้ preview) แล้ว `ore_ai::brief` เขียนเมลลง `<mail>` มีเลขกำกับ (ฉบับที่เกินงบ → `left_out`
  บอกผู้ใช้ใต้คำตอบ) → ไฟล์ที่เพิ่มไว้ถูกอ่านจาก disk (`Files`, ดูไฟล์แนบเป็น context) → `Task::Chat(Question)` → `chat::sent`
- **streaming** — worker ถามด้วย `Http::listen`: แต่ละส่วนที่มาเข้า `Listening::hear` (SSE ของแต่ละ provider → ข้อความที่เพิ่ม)
  แล้วเขียนลง `Coming` ที่หน้าต่างอ่านตอน poll (`chat::wrote`); จบแล้ว `Listening::end(status)` ให้คำตอบทั้งก้อนหรือ `Failure`.
  Stop ตั้งธงใน `Coming`: ผู้ฟังบอกพอ connection จึงถูกปิด ไม่รอคำตอบที่ไม่มีใครอ่าน. provider ที่ตอบทีเดียว (JSON ทั้งก้อน)
  ได้ผลเดียวกันผ่าน `end`
- **⌘J** — คีย์เดียวของผู้ช่วยทุกที่: ระหว่างเขียนเมล (`Dock::takes_text`) เป็น Write with AI… ของ composer ไม่ว่า keyboard
  อยู่ไหน, นอกนั้นเปิด/ปิดแผงข้างเมล; menu bar แสดงคีย์ข้างรายการเดียวเสมอ (`keys::offer` / `keys::composing`)
