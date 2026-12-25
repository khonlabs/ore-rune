---
sources:
  - features/composer/src
---

# Composer ในหน้าต่าง (`features/composer`)

เกี่ยวข้อง: [เขียนเมล: เนื้อหาและ draft](drafts.md), [ตอบและส่งต่อ](answers.md), [ไฟล์ในข้อความ](files.md), [รูปในเนื้อความ](pictures.md), [ตั้งเวลาส่ง](scheduling.md)

- **`Dock`** — composer ทั้งหมดของหน้าต่าง แต่ละอันมีที่ (`Seat`): `Corner` เกาะมุมล่างด้านท้าย หรือ `Inline` ใต้ conversation ที่มัน
  ตอบ. `Shown` = `Minimized` | `Corner(id)` | `FullSize(id)` | `Inline(id)` คืออันที่อยู่ข้างหน้า (กำลังเขียน: `front()`; key,
  คำถาม, ⌘J ไปที่มัน); `expanded()` คืออันที่ขยายที่มุมเท่านั้น. `bring_forward(id)` เอาอันไหนขึ้นหน้า (focus ใน field ของมันก็ทำ),
  `pop_out(id)` ย้ายคำตอบไปมุม (ปุ่ม Pop Out, หรือไป Subject ที่มีแต่ที่มุม; เมนูชนิดคำตอบของการ์ดปิดไปด้วย), `covers_foot()` = มี composer ที่มุม (ขยายหรือย่อ)
  ทับท้าย pane. ที่มุมขยายได้ทีละอัน ที่เหลือย่อเหลือ title bar เรียงเก่าไปใหม่; ที่มุมกว้างเท่าที่ layout ล่าสุดบอก (`room`, จาก `on_layout` ของแถว):
  อันที่ขยายคงความกว้างของมันเท่าที่ที่พอ ข้างมันอันที่ย่อบีบได้ถึง `MINIMIZED_MIN_WIDTH` ที่เหลือที่เก่าสุดหลบไปอยู่ในปุ่ม
  "N More" ที่ต้นแถว (`panel::fit`, `giving_way`) ซึ่งเปิดเมนูของพวกมัน เลือกแล้วอันนั้นขยาย — ไม่มีอันไหนตกขอบหน้าต่างจนกดไม่ถึง; `Opened` = `New` | `Answer(message, Answer)` | `Edit(message)` — ขอคำตอบ
  หรือ draft เดิมซ้ำคือดึง composer เดิมขึ้นมา; `Stage` = `Preparing` | `Writing`
  - **พิมพ์ได้ก่อนเมลต้นทางมาถึง (`preparing.rs`)** — คำตอบที่ยัง `Preparing` มีกล่องพิมพ์จริงซึ่งถือ keyboard อยู่
    (`Opened::ahead_field`: To ของ Forward, ข้อความของ Reply) สิ่งที่พิมพ์
    ระหว่างรอไปอยู่ต้นข้อความเมื่อมันเริ่ม พร้อม caret ที่เดิม รวมคำที่ input method ยังประกอบไม่จบ; ปิดหรือทิ้งขณะที่พิมพ์ไว้แล้วถาม
    แบบข้อความที่ยังไม่มีที่เก็บ. draft จากที่อื่นไม่มีกล่องพิมพ์ เพราะคำของมันยังไม่มาให้พิมพ์ต่อ แต่ที่ของมันถือ keyboard ไว้ (`held`,
    `composer-{n}-opening`): คีย์ที่ไม่มี ⌘/⌃ ถูกกลืน ไม่งั้นตัวอักษรที่พิมพ์กลายเป็นคีย์ลัดของเมลที่อยู่ข้างหลัง (⌫ ลบมันได้).
    เมื่อเริ่มแล้ว field ได้ keyboard เฉพาะเมื่อผู้ใช้รออยู่ที่นั่น (`is_typed_ahead_in`) ไม่ดึงไปจากช่องค้นที่เขาพิมพ์อยู่
  - **คำตอบแบบ Gmail (`inline.rs`)** — Reply / Reply All / Forward ขณะ reader แสดง conversation ของข้อความนั้น
    (`ComposerHost::answers_here`: app ดูว่า page pane แสดงอยู่และ conversation ที่เปิดมีข้อความนั้น — กติกาเดียวที่ `inline::shown_at`
    ใช้ตัดสินทั้งการ์ดที่วาด, draft ที่ reader ไม่วาดซ้ำ และ composer ที่ต้องพามามุม) เปิดเป็นการ์ดใต้ข้อความสุดท้าย
    (`surface::card`, ขึ้นมาหนึ่งก้าว): face ของ From, ไอคอนชนิดคำตอบ, ชื่อผู้รับบรรทัดเดียว (กดแล้วแสดง To/Cc/Bcc แทน:
    `Writing::shows_recipients`), Pop Out; ข้อความเริ่ม 4 บรรทัดแล้วโตตามที่เขียน, ท้ายการ์ดเหมือน composer ที่มุม (`sheet`).
    หน้าเลื่อนไปหาการ์ดทุกครั้งที่มันขึ้น (`inline::reveal`, `Tx::scroll_center`) เป็นการเลื่อนครั้งเดียวตั้งแต่กด Reply จนการ์ดนิ่ง แม้
    ต้นทางมาถึงกลางทาง: `Writing::comes_up` บอกว่าการ์ดกำลังขึ้น ช่องที่ได้ keyboard จึงไม่กระโดดไปหา caret เองจนตัดการเลื่อน และ
    `composer::comes_up` ให้ `App::poll` ขอ `Tx::animated` (Rune ให้สิ่งที่ thread อื่นนำมาขึ้นทันที แต่นี่ยังเป็นผลของการกดนั้น). เล็งทั้งการ์ด ยกเว้นเมื่อมันแสดงเมลที่ห่ออยู่
    (Forward) ซึ่งเล็งแค่ส่วนที่เขียน เพราะของที่สูงกว่า pane เลื่อนไปหยุดที่ท้ายของมัน และ To จะหายไปเหนือขอบ; เลื่อนอีกครั้งเมื่อข้อความ
    ข้างบนอ่านเสร็จ (`ComposerHost::awaits_text_of`) เพราะมันเพิ่งยาวขึ้นและดันการ์ดลงไป (Reply จาก notification). ที่อื่น (calendar,
    page pane ปิด) คำตอบเปิดที่มุมเหมือนเดิม
  - **เปลี่ยนชนิดคำตอบ (`answering.rs`)** — ไอคอนชนิดคำตอบ + ▾ บนการ์ดเปิดเมนูแบบ Gmail (`InMenu::Answering`): Reply / Reply All /
    Forward (radio; ชนิดที่ composer อื่นตอบข้อความนั้นอยู่แล้วกดไม่ได้), Edit Subject (pop out แล้ว keyboard ที่ Subject), Pop Out.
    `answering::switch` คิดคำตอบใหม่จาก `compose::answer` ด้วยสิ่งที่ enclosure เก็บไว้ (`said`, `html`, รูป) แล้ว
    `Draft::answer_as` เปลี่ยนผู้รับ From หัวเรื่อง in-reply-to/references และ enclosure — From ที่ผู้ใช้เลือกเอง (`Writing::chose_from`) และ
    หัวเรื่องที่เขาแก้ คงอยู่เหมือนสิ่งที่เขาเขียนกับ Bcc (reply กับ forward ไปจากคนละ address ได้: [ตอบและส่งต่อ](answers.md)) และคนที่ผู้ใช้
    เพิ่มเองใน To/Cc ก็อยู่ (`Heading` จำว่าคำตอบเริ่มจากใคร จึงแยกได้ว่าใครถูกเพิ่ม); Forward ที่กลับเป็น reply ไปหาแค่คนใน
    conversation กับคนที่เพิ่มไว้ตอนเป็น reply (`Added`) ไม่ใช่คนที่ตั้งใจจะ forward ให้ รวมทั้งใน Bcc; reply ที่ถูกเอา quote ออกยังไม่มี quote. `Carrying` (`Nothing` | `Asked` | `Carried { files, left_out }`) ของแต่ละ composer: เปลี่ยนเป็น Forward ขอ
    `read_message(Reads::Forwarded)` (`Asked`; `Dock::is_preparing`/`is_settled` รอมัน) → `start::read` ส่งให้ `answering::carry` ซึ่งแนบไฟล์
    และใส่ข้อความเต็มของเมล เก็บทันที (`autosave::Event::Changed`); เปลี่ยนกลับเป็น reply เอาเฉพาะไฟล์ที่ forward พามาออก. ไฟล์ที่
    พามาไม่นับว่าคนเขียน (`Composer::holds_theirs`, `Draft::says_anything` ไม่นับไฟล์) forward ที่ไม่ได้เขียนอะไรจึงหายไปเมื่อออกจาก
    conversation
    ส่วนที่เขียนของการ์ดมี key ตามชนิดคำตอบ (`composer-{n}-written-answer-{way}`) ในกรอบ `motion::stepping`: เปลี่ยนชนิดแล้วของเดิมไป
    ทันทีและของใหม่จางเข้าที่เดิม แทนการไหลผ่านกันระหว่าง field และ forward ที่เพิ่งแสดง
  - `composer::follow_reader(host)` จาก `App::poll`: คำตอบที่ reader ไม่แสดง conversation ของมันแล้ว — ข้อความที่ตอบหายไป
    → ไปมุม (ที่เขียนไว้ยังอยู่); ไม่มีอะไรเป็นของคนเขียน (ข้อความนอกจาก signature, รูป, ไฟล์ที่เขาแนบเอง, ผู้รับหรือหัวเรื่องที่เขาแก้)
    → ทิ้ง; มี (`Composer::holds_theirs`, รวมคำสั่งที่พิมพ์ไว้ให้ผู้ช่วย AI และข้อความที่มันกำลังเขียน) → ออกจากข้างหน้า รอ conversation ของมันกลับมา. ขอคำตอบเดิมจากที่ที่ไม่เห็น conversation ของมันพามันไปมุม
  - `composer::open(host, Request)`: ข้อความใหม่และ draft ที่เขียนที่นี่เริ่มทันที; คำตอบและ draft จากที่อื่นขอ
    `read_message` → app อ่าน body (+ ไฟล์เมื่อ forward หรือ take up) บน disk thread หลัง save → `composer::read`; ได้ไม่ครบที่ขอ
    (quote ได้แค่ preview, ไฟล์ที่หาไม่เจอ) composer บอก
  - สิ่งที่มีของผู้ใช้ตั้งแต่เริ่มถูกเก็บทันที (`start::keep`): ที่พิมพ์ไว้ก่อน, ที่ผู้ช่วยเขียนให้, เมลที่ Forward as Attachment — ปิดโดยไม่แตะก็อยู่ใน Drafts.
    ที่ `mailto:` หรือคำตอบเติมให้ไม่นับ
  - **`Originals` (`app/compose/originals.rs`)** — state machine ต่อ composer ที่ยัง `Preparing`: `Disk` → body หรือไฟล์ไม่อยู่ที่นี่ →
    `Server { read }` (ขอ server ทั้งฉบับ `Wanted::Now`, เก็บสิ่งที่ disk อ่านได้ไว้) → มาแล้ว → `Downloaded` (อ่าน disk อีกครั้ง
    หลัง save: body และไฟล์ที่เพิ่ง list เช่นของ Graph) → เริ่ม; server ให้ไม่ได้หรือไม่มี server (เมลที่อยู่ที่นี่อย่างเดียว,
    account รอ sign in) → เริ่มจาก `read` ทันที (preview + บอกว่าไม่ครบ). เมลที่มาถึงขณะ disk ยังอ่านอยู่ (reader ขอไว้ก่อน)
    → `Overtaken`: อ่านซ้ำแทนการขอ server รอบสอง; composer ที่ปิดระหว่างรอ (รวมของ account ที่ลบ) ถูกลืม
    (`Dock::is_preparing`)
  - **ถามทีละอย่าง (`asking::Questions`)** — `Asking` คือสิ่งที่ถามอยู่ทับหน้าต่างขณะ composer อยู่ข้างหน้า: เมนูของมันเอง (`Asking::InMenu`), dialog ที่ผู้ใช้เปิด, คำถามก่อนทิ้ง
    หรือปิด (ขยาย composer ที่ย่ออยู่ให้เห็น) และ `Alert` สิ่งที่ต้องบอก (อ่านแล้วอาจพาไป field ที่ต้องแก้); ระหว่างถามคีย์ของหน้าต่างไม่ทำงาน
    (`Dock::is_asking`). สิ่งที่ Ore มีจะบอกเองมาทาง `tell` และ**รอคิว**จนที่ถามอยู่ตอบแล้ว: ไฟล์ที่แนบไม่ได้ต้องไม่ทับ link ที่กำลังพิมพ์หรือคำถามที่กำลังจะตอบ;
    `ask` คือสิ่งที่ผู้ใช้หันไปเปิดเอง จึงมาแทนที่ถามอยู่ และ alert ที่ยังไม่ได้อ่านกลับมาทีหลัง. เรื่องเดิมที่เปลี่ยนอีกก่อนอ่าน (account ที่ลบต่อ ๆ กัน) บอกครั้งเดียวตามที่เป็นตอนนี้ (`tell_anew`). composer ที่รอปิดเมื่อไฟล์มาครบ
    (`CloseWithoutFiles`) ไม่ปิดเองถ้ามีเรื่องที่ยังไม่ได้บอก
  - **From ที่หายไป (`following.rs`)** — ที่เขียนไว้ไม่หาย: ข้อความย้ายไปที่ที่เหลือแล้วบอก (ข้อความเดียวกับ Ore เดิม)
    - `composer::account_removed(host, id)` (ก่อน store ลบ account): composer ที่เขียนจากมันไป account แรกที่เหลือและมี Drafts
      (`Writing::moved_to` → `Event::Changed` เก็บทันที — `save_draft` ของ store ย้าย draft ฉบับเดิมไป Drafts ของ account นั้น)
      แล้วบอก "Account Removed"; ไม่มี → ข้อความไม่มีที่เก็บ: autosave ข้าม (`is_kept_somewhere`), ปิดแล้วถาม (`Asking::Close`);
      composer ที่ยัง `Preparing` คำตอบหรือ draft ของเมลของมันปิด เพราะสิ่งที่จะเริ่มจากไปกับ account — เว้นแต่ผู้ใช้พิมพ์ไว้แล้ว
      ซึ่งไปต่อเป็นข้อความใหม่ (`start::go_on_without`); Forward ที่ยังรอไฟล์ของเมล
      ของมัน (แม้ส่งจาก account อื่น) เลิกรอ ส่งได้โดยไม่มีไฟล์เหล่านั้น และบอกในข้อความเดียวกัน
    - `composer::follow_accounts(host)` หลัง sync poll ที่เปลี่ยน store: ข้อความที่ไม่มีที่เก็บ
      → account แรกที่มี Drafts (account ที่เพิ่งเพิ่มมีเมื่อ server list mailbox แล้ว) และคำถามก่อนปิดหายไป; เรียกซ้ำโดยไม่มีอะไร
      มาใหม่ไม่เปลี่ยนอะไร
    - address ที่ account ไม่ส่งจาก (alias ที่เอาออก, หรือ draft จากที่อื่นซึ่งใช้ alias ที่ Ore ยังไม่ได้ list) ยังเป็นที่ผู้ใช้เลือก: `Draft::from`
      ไม่เปลี่ยนเองเลย จึงไม่มีทางไปในนามอื่นหรือถูกเก็บทับในนามอื่น. ว่ามันส่งไม่ได้อ่านจาก account ทุกครั้ง (`fields::is_from_unavailable`): แถว From
      แสดงมันพร้อมคำเตือนแม้ account มี address เดียว (การ์ดใต้ conversation กางแถวผู้รับออกให้เห็น), กด Send แล้วบอก "From Address Unavailable";
      เลือก address อื่น หรือ alias กลับมาในรายการ ก็ส่งได้
  - **draft ที่ไปจาก Drafts โดยไม่ใช่ composer ของมัน (`following::follow_drafts`)** — ส่ง ลบ หรือเขียนทับจากเครื่องอื่นขณะ composer
    เปิดอยู่: ถ้าเก็บต่อเงียบ ๆ draft ที่จบไปแล้วจะกลับมา และกด Send คือส่งซ้ำ. `Writing::filed` คือเมลที่ draft file ไว้ (ที่ save ล่าสุดคืนมา
    หรือ draft ที่เขียนที่อื่นที่ take up มา); เมลนั้นไม่ใช่ draft แล้ว (`MailStore::is_draft`: อยู่ใน Drafts และไม่อยู่ใน Trash — Gmail ยังติด
    label DRAFT ให้ draft ใน Trash; จึงนับที่ทิ้งจาก list ของ Ore เองด้วย) → `Saving::Left { changed }` ซึ่งนาฬิกาไม่เก็บ
    และ composer ถาม `Asking::Left` เมื่อไม่ได้ถามอย่างอื่นอยู่และยังมีอะไรให้เขียนต่อ; เมลนั้นกลับเป็น draft เอง (undo การทิ้ง) → `Event::Back`:
    คำถามหายไป ส่วนที่แก้ระหว่างนั้นถูกเก็บ. Keep Writing → เก็บทันทีเป็น draft อีกครั้ง (`go_on_anyway`; ที่อยู่ใน Trash ออกมา), Close Message →
    ปิดโดยไม่แตะ store (`let_go`). ส่งหรือตั้งเวลาขณะนั้นถามก่อนเสมอ (`leaving::ready`); ปิดหรือออกจาก Ore ก่อนตอบเก็บเฉพาะที่แก้หลังจากมันไป
    (`changed`: ส่วนนั้นอยู่ที่นี่ที่เดียว) และไม่ลบสำเนาใน Trash ถาวร. เรียกต้น `composer::poll` ทุกครั้ง (ก่อนเก็บอะไร) และหลัง sync ที่เปลี่ยน store. ถูกแก้หรือลบไม่แยกบอก:
    server บอกแค่ว่าสำเนาหายไป
  - คีย์ของ composer มาก่อน field (`keys.rs`): ⇧⌘D ส่ง, ⇧⌘A แนบไฟล์, ⌘Z เอาไฟล์ที่เพิ่งเอาออกคืน ([ไฟล์](files.md)), ⇧⌘⌫ ทิ้ง, ⌥⌘1–4 ไป To/Cc/Bcc/Subject; ⌘N ของหน้าต่าง
    ทำงานจากใน composer ด้วย. คีย์รูปแบบของ Gmail ทำงานเมื่ออยู่ในข้อความ: ⌘B/⌘I/⌘U, ⇧⌘X ขีดฆ่า, ⇧⌘7 / ⇧⌘8 รายการเลข /
    จุด, ⇧⌘9 quote, ⌘[ / ⌘] indent, ⌘\\ ล้างรูปแบบ, ⌘K ลิงก์
  - Return ในข้อความขึ้นบรรทัดใหม่เสมอ รวมกล่องที่พิมพ์ได้ก่อนเมลต้นทางมาถึง (`widgets::writing_area`, [Design system](../design/design-system.md));
    ส่งต้องมี ⌘ จึงไม่มีทางส่งเพราะขึ้นบรรทัด. ⇧Return ต่างกันแค่ในรายการ: บรรทัดใหม่ในข้อเดิม ([เขียนเมล](drafts.md)). ขณะที่ input method
    ประกอบคำอยู่ Return เป็นของมัน
  - field ที่ได้ keyboard (⌥⌘1–4, alert, Tab) เลื่อนกลับมาให้เห็นแม้ข้อความยาวเลื่อนมันออกไป; คำที่ยาวกว่าบรรทัดใน body
    (เช่นลิงก์) ตัดขึ้นบรรทัดใหม่ (`wrap_anywhere`) ไม่ล้นขอบ composer
  - วางข้อความหลายบรรทัดลง field บรรทัดเดียว (`on_input_paste` ของ To/Cc/Bcc/Subject): field ของ Rune ตัด line break ทิ้ง
    คำสองฝั่งจึงติดกัน ("HelloBcc:", "a@x.comb@y.com") — Subject ต่อบรรทัดด้วยช่องว่าง (`ore_core::joined_lines`), field address
    ให้บรรทัดละ entry คั่นด้วย comma (`pasted_entries`, เช่นคอลัมน์ที่ copy จาก spreadsheet); ไม่มี line break ปล่อยให้ field วางเอง
  - ข้อความที่ลากจากแอปอื่นมาวางบน field: editor ของ Rune รับ text drop เองแล้ว (ตัดขึ้นบรรทัดทิ้งใน field บรรทัดเดียว คำสองฝั่ง
    จึงติดกัน) field ของ header จึงมี drop zone ของตัวเองทับทั้ง field (`fields::drop_zone`: `on_drop_text` อย่างเดียว pointer
    และ keyboard ยังถึง editor ข้างใต้ — zone ที่วาดทีหลังชนะ) ส่วน body รับตรงขอบรอบ editor:
    อ่านตำแหน่งในข้อความใต้จุดที่ปล่อย (`Tx::drop_point` → `Tx::text_offset_at` บน editor ของ rune-kit,
    `<field>/value/input` หรือ `<body>/input`) แล้วใส่ตรงนั้น — Subject บรรทัดเดียว (`joined_lines`), body ตามที่เป็น;
    field address ต่อท้าย entry ที่มีอยู่ (`pasted_entries` แบบเดียวกับที่วาง) เพราะวางกลาง entry อื่นจะทำให้ทั้งคู่เสีย; field นั้นได้ keyboard,
    undo ได้ทีละครั้ง; ลากไฟล์ (พร้อมข้อความ) ยังไปที่การแนบไฟล์ของ composer
  - ผู้รับเป็นชิปแบบ Gmail (`recipients.rs`): แต่ละคนใน To/Cc/Bcc เป็น `Mark::Pill` ของ Rune ที่ id คือ entry ตามที่ส่ง
    (`Ploy Srisuk <ploy@example.com>`) และแสดงชื่อ (ไม่มีชื่อก็ address; ชื่อที่อ่านเป็น address อื่นก็ทั้งคู่ ไม่ให้ส่งผิดคน) — caret ข้ามทั้งชิป, Backspace ลบทั้งคน, copy ได้
    address (`pill_copy_text`). draft ยังเก็บ field เป็นข้อความ (`recipients::field`: id ของชิปกับคำที่พิมพ์ คั่นด้วย comma).
    entry กลายเป็นชิปเมื่อจบแล้ว (`ore_core::finished_entries`: หลัง `,` `;` `>` หรือ address ครบแล้วตามด้วยช่องว่าง — ที่ยัง
    พิมพ์อยู่อย่าง `ploy@x.co` ไม่นับ), เมื่อเลือกจากคำแนะนำ, เมื่อวาง/ลากมา, และทุก entry ที่เป็น address เมื่อออกจาก field;
    ที่ไม่ใช่ address คงเป็นคำให้ผู้ใช้แก้. ชิปเกิดตรงที่ entry ยืนอยู่ (`ore_core::typed_entries` บอกช่วงของแต่ละ entry,
    `replace_with_pill` ใน `undo_group` เดียว) ลำดับจึงเป็นตามที่พิมพ์ caret ไม่กระโดด เป็น undo หนึ่งครั้งและประวัติก่อนหน้ายังอยู่
- **autosave (`autosave.rs`)** — state machine `Saving`: เก็บ `PAUSE` (0.5 s) หลังหยุดพิมพ์ และทุก `LONGEST` (5 s) ระหว่างพิมพ์ต่อ
  งานเขียนยาว ๆ จึงไม่เสี่ยงทั้งก้อน; ปิด composer เก็บที่ยังไม่เก็บทันที และ draft ที่ไม่เหลืออะไรถูกทิ้ง ไม่ค้างใน Drafts
  (`leaving::leave` ตัวเดียวทั้งตอนปิด composer และตอน Ore ปิด).
  account ที่ยังไม่มี Drafts (เพิ่งเพิ่ม, server ยังไม่ list) → `Unkept`: ถือว่ายังไม่เก็บ, `follow_accounts` เก็บทันทีที่มี Drafts
  และการแก้ครั้งถัดไปลองเก็บใหม่ (`Edited`) — เปลี่ยน From ไป account ที่มี Drafts จึงกลับมาเก็บเอง. draft ที่ไปจาก Drafts
  โดยไม่ใช่ composer ของมัน → `Left`: ไม่เก็บกลับเองจนผู้ใช้บอกว่าเขียนต่อ (`GoOn`) หรือมันกลับมาอยู่ใน Drafts เอง (`Back`)
- **ส่งและปิดรอไฟล์ของ Forward (`Dock::can_send`, `Composer::awaits_files`)** — composer ที่เปลี่ยนเป็น Forward ขณะไฟล์ของต้นทาง
  ยังมาไม่ถึง ส่งไม่ได้จนมาครบ (ปุ่ม, คีย์, ตั้งเวลา ถามที่เดียวกัน); ปิดก็รอ: `Asking::CloseWithoutFiles` แล้วปิดเองเมื่อมาครบ
- **ออกจาก Ore (`quitting.rs`)** — `leaving::loses` ตอบที่เดียวว่าปิด composer แล้วอะไรหาย (ข้อความที่ไม่มีที่เก็บ, ไฟล์ที่ยังมาไม่ถึง)
  ทั้งตอนกดปิดและตอนออก. `App::may_quit` ถาม `composer::may_quit` ก่อนสิ่งอื่น ([ออกจาก Ore](../app/quitting.md)): มีอะไรจะหาย → composer
  นั้นขึ้นหน้าแล้วถามคำถามเดียวกับตอนปิด, Settings ปิดไม่ให้บัง, `QuitResponse::Defer`; `App::follow_quit` → `composer::quit_answered`:
  `GoOn` → `Tx::request_quit` (ถาม composer ถัดไปต่อ), `Stay` → `Tx::cancel_quit`. composer อื่นหรือสิ่งที่ต้องบอก (`Composer::is_telling`) ขึ้นมาแทนคำถาม = `Stay`
  ไม่ให้ Ore ปิดตัวเองทีหลัง และไม่ทิ้งการปิดให้ค้างไร้คำตอบ. ปิดเครื่องบน Windows ไม่รอคำตอบ
- **กลับมาเขียนต่อ (`composer::go_on(host, draft)`)** — Undo Send, Edit จาก Outbox และการส่งที่ถูกปฏิเสธ เปิด `Draft` ที่ถือไว้
  โดยตรง ไม่ผ่านเมลใน Drafts จึงไม่หายแม้ account ไม่มี Drafts
