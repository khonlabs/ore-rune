---
sources:
  - crates/ore-mime/src
  - crates/ore-core/src/address.rs
---

# Mail format (`ore-mime`)

เกี่ยวข้อง: [เมลที่ผู้ส่งเขียนผิด](careless-senders.md), [ไฟล์แนบ](attachments.md)

เมลที่เข้ามาเป็นข้อมูลจากใครก็ได้ที่ส่งเมลได้ ทุก reader จึง lenient (อ่านเมลพัง ๆ ในโลกจริงได้ ดู [เมลที่ผู้ส่งเขียนผิด](careless-senders.md)) และ **linear ใน
ขนาด input เสมอ** ไม่ว่าจะถูกประดิษฐ์มาอย่างไร (encoded words ที่ไม่ปิด, tag ที่ไม่ปิด, multipart นับแสน part,
grapheme ที่มี combining mark นับแสน) — test ของแต่ละ module มี input แบบนี้ขนาด 1 MB

- **อ่าน:** `ParsedMessage::parse(&bytes)` → `part::parse` (tree ที่ยืม body จาก bytes ไม่ copy; จำกัด
  `MAX_DEPTH` 24 ชั้น, `MAX_PARTS` 1,000 node) → `packed::unpack` เปิด part ที่ห่อของอื่นไว้
  ([`winmail.dat`, `smime.p7m`](careless-senders.md#part-ที่ห่อของอื่นไว้)) → `Layout` ตัดสินจาก `Outline` (tree ที่ไม่มี body) ว่าแสดงอะไรและ
  อะไรเป็นไฟล์ → `content()` คืน `ore_core::Body` + preview + `Attachment` ที่ชื่อไฟล์ถูก sanitize แล้ว
  - preview (`text::snippet`) เป็นทางเดียวของทุก provider รวม `snippet` ของ Gmail และ `bodyPreview` ของ Graph เพราะสองอันนั้นก็มีของที่แถวไม่ควรแสดงติดมา:
    ตัวอักษรที่มองไม่เห็นซึ่งจดหมายข่าวเติมท้ายบรรทัดแรก (U+034F, U+200C, U+FEFF …), `[cid:…]` และ `<https://…>` ที่ Outlook เขียนแทนรูปและลิงก์,
    `[image: …]` ของ Gmail และเส้นที่พิมพ์ด้วย `____`. ทำครั้งเดียวตอนเมลมาถึงแล้วเก็บลง disk: ที่ Ore รุ่นก่อนเก็บไว้พร้อมตัวที่มองไม่เห็นถูกตัดครั้งเดียวตอนไฟล์ถูกยกขึ้นรุ่นใหม่
    (`ore-store/src/schema/previews.rs`)
  - `Layout` ใช้ร่วมกันทุก provider: IMAP BODYSTRUCTURE และ Gmail payload สร้าง `Outline` เองได้โดยไม่ต้องมี bytes.
    outline บอกไม่ได้ว่าหน้าแสดงรูปไหนด้วย `cid:` จึงเดา (รูปที่มี Content-ID ใน `related` = แสดง); HTML เท่านั้นที่บอกจริง เมลที่อ่านทั้งฉบับ
    จึง list ไฟล์ของมันใหม่ทับของ server
  - `HeaderSummary::of_message` อ่านแค่ header block (sync ไม่ต้อง parse ไฟล์แนบ); `traits` คือส่งมาอย่างไร
    (`ore_core::Traits`: `List-Post` → discussion, `List-Id` / `List-Unsubscribe` / `Precedence: bulk|list|junk` → bulk,
    `Auto-Submitted` ที่ไม่ใช่ `no` → automated) ที่ `listed` ใช้เดาหมวดของเมล (ดู [แท็บของ Inbox](inbox-tabs.md))
  - `listed(reference, received)` → `Header` แบบที่ server list เมลฉบับนั้น (preview และ attachments ตรงกับที่
    `content()` ให้เมื่อดาวน์โหลด); ที่ file, flag และ conversation id เป็นของ server — ผู้เรียกเติมเอง
- **เขียน:** `builder::build(&OutgoingMessage, Purpose, Stamp)` — `Stamp { date, unique }` มาจากผู้เรียก builder
  จึงไม่อ่านนาฬิกาหรือสุ่มเอง (bytes เดิมทุกครั้งสำหรับ stamp เดิม); ทุกค่าที่มาจากเมลขาเข้า (ชื่อ, id, ชื่อไฟล์)
  ผ่าน `single_line`/`addr_spec` ก่อนลง header และทุกบรรทัดไม่เกิน 998 octets; บรรทัดที่มี encoded word ไม่เกิน 76 (RFC 2047 §2:
  `<address>` จึงขึ้นบรรทัดของตัวเอง)
  - **`Built`** ถือ part ไว้เป็นต้นไม้ (`builder/entity.rs`) ที่ยืมไฟล์มา ไม่ใช่ bytes: `bytes()` เขียนครั้งเดียวลง buffer
    ที่รู้ขนาดก่อน (`size()`) ซึ่ง Gmail ใช้เป็น body ของ request เลย, Outlook หยิบไฟล์และรูปออกก่อน (`take_files`, `take_pictures`)
    จึงไม่เคย encode มัน. ไฟล์ 100 MB ส่งทาง SMTP ใช้ memory เพิ่ม 137 MB (ตัวข้อความ) ทาง Outlook 4 MB. สำเนาของผู้ส่ง (Sent, และที่
    ให้ Gmail กับ Outlook ซึ่งเอา Bcc ออกเองตอนส่ง) คือ `senders_copy()` ที่มี `Bcc:` พร้อมชื่อ
  - HTML กับรูปที่มันแสดงเป็น `multipart/related; type="text/html"` (RFC 2387 §3.1 บังคับให้บอกว่า part หลักเป็นชนิดไหน)
  - **คำไปสองแบบเสมอ** (`multipart/alternative`: plain text แล้ว HTML) แม้ผู้ใช้ไม่ได้จัดรูปแบบ อย่าง Gmail เพราะ plain text อย่างเดียวถูกอ่านเพี้ยน: Outlook
    [ต่อบรรทัดที่มันคิดว่าเกินเข้าด้วยกัน](https://learn.microsoft.com/en-us/outlook/troubleshoot/message-body/line-breaks-are-removed-in-posts-made-in-plain-text),
    Thunderbird แสดงเป็นตัวพิมพ์ดีด. HTML ไม่มีใครทำลิงก์ให้ builder จึงทำเอง. ส่วน plain text ไม่ตัดบรรทัด (Gmail ตัดที่ 78): ย่อหน้าหนึ่งเป็นบรรทัดเดียวใน
    quoted-printable จึงไม่ต้องมี `format=flowed` และไม่มีบรรทัดไหนบนสายเกิน 76. ราคา: คำหนักสองเท่า และ list ที่ไม่รับ HTML (เช่น LKML) ไม่รับเมลจาก Ore เหมือนที่ไม่รับจาก
    Gmail ตามที่ตั้งมา
  - **ไปแต่ Bcc** → `To: undisclosed-recipients:;` ในฉบับที่ออกทาง SMTP: header ที่ไม่บอกใครเลย บาง server เติมผู้รับจาก envelope ให้ทุกคนเห็น (sendmail
    [`NoRecipientAction`](https://www.oreilly.com/library/view/sendmail-4th-edition/9780596510299/ch24s09s81.html)). `senders_copy()` และ draft บอก `Bcc`
    อยู่แล้ว จึงไม่มีมัน
  - **Message-ID ของเมลที่ตอบ** ใน `In-Reply-To` และ `References` ไปตรงทุกตัวอักษรแม้หน้าตาแปลก (`safety::message_id`): โปรแกรมอื่นหา conversation ด้วยการเทียบทั้งตัว. ที่ทำ
    header พัง ยาวเกินบรรทัด หรือนอก ASCII (ทั้งเมลจะต้องใช้ SMTPUTF8) ไม่ไปเลย ดีกว่าไปผิดตัว. `References` ที่ยาวถูกตัดตั้งแต่ตอนอ่าน เหลือตัวแรกและตัวล่าสุด
    (`trim_references`)
  - **ชื่อไฟล์** (`builder/names.rs`) เขียนสองที่ เพราะแต่ละ client อ่านคนละที่: `filename*=UTF-8''…` (RFC 2231) ใน
    `Content-Disposition` ให้ client ปัจจุบัน และ encoded word ใน `name="…"` ของ `Content-Type` ให้ Outlook กับ client เก่า
    (ผิดมาตรฐานแต่ทุกตัวอ่านออก; Thunderbird เขียนคู่นี้, Exchange อ่าน `filename` ก่อนแล้วจึง `name`:
    [MS-OXCMAIL](https://learn.microsoft.com/openspecs/exchange_server_protocols/ms-oxcmail)). **ไม่ตัดชื่อเป็น `filename*0*`** จนกว่าจะเกิน
    900 octets: Outlook แสดงชื่อที่ถูกตัดเป็น "Untitled attachment 00001". ชื่อที่มี `"` หรือ `\` หรือหน้าตาเหมือน encoded word ไปแบบ
    encode ด้วย เพราะแต่ละ client แกะ escape ไม่เหมือนกัน. ชื่อเป็น NFC (macOS แยกสระและวรรณยุกต์ออกจากกัน Windows แสดงมันแยกอย่างนั้น)
    และ `/` กับ `\` เป็น `-` เพราะคือตัวคั่น folder ของระบบอื่น. รูปในเนื้อความก็มีชื่อ (ชื่อไฟล์ที่ผู้ใช้วาง หรือ `image.png`) ไม่อย่างนั้นบาง client แสดงเป็น "noname"
  - **ไฟล์** เป็น base64 เสมอ แม้เป็นข้อความ (`.csv` ที่ขึ้นบรรทัดด้วย LF ถึงปลายทางตรงทุก byte); ไฟล์ข้อความที่เป็น UTF-8 นอก ASCII บอก
    `charset=utf-8` เพราะที่ไม่บอกถูกอ่านเป็น ASCII (RFC 2046 §4.1.2). แบบอื่นไม่บอก: ไฟล์ที่ส่งต่อรู้แค่ชนิดของมัน เพราะ parameter ของต้นทางไม่ถูกเก็บ
  - **เมลที่แนบมา** (`message/rfc822`) ห้าม encode (RFC 2046 §5.2.1; client ที่เจอ base64 แสดงเมลว่างหรือไม่แสดงเลย) จึงไปตามที่เป็น
    ด้วย 7bit หรือ 8bit, LF เดี่ยวเป็น CRLF. ที่ไปอย่างนั้นไม่ได้ — มี NUL, CR เดี่ยว, บรรทัดเกิน 998 octets, 8-bit ใน `message/*` ชนิดอื่น — และ
    `multipart/*` ไปเป็น `application/octet-stream` ตรงทุก byte ชื่อเดิม: เปิดได้ แต่ไม่แสดงในเมล. server ที่ไม่รับ 8-bit ได้
    `in_seven_bits()` ซึ่งทำอย่างเดียวกันกับเมลแนบที่เป็น 8-bit
  - **สิ่งที่เป็นของเจ้าของเมลเท่านั้น** — ที่ส่งออกไปไม่มี `Bcc` และ `X-Ore-*` เลย: `Bcc` อยู่แค่ใน `senders_copy()` และ `X-Ore-Draft-ID` แค่ใน `Purpose::Draft`.
    source ของเมลที่ส่งไปแล้วหรือของ draft จึงมีสองอย่างนี้ Forward as Attachment ให้คนอื่นอ่าน source นั้น จึงผ่าน `passing_on::for_others` ก่อน: ตัด
    field พวกนี้ (และ `Resent-Bcc`) ทั้ง field ออกจาก header บนสุด ที่เหลือตรงทุก byte. Download Message เป็นไฟล์ของผู้ใช้เอง ได้ตามที่เป็น
  - address ใน header และ envelope ผ่าน `address::mailbox` = `addr_spec` + `ore_core::ascii_domain`: โดเมนนอก ASCII
    เป็น A-label (`ploy@ตัวอย่าง.ไทย` → `ploy@xn--72c1a1bt4awk9o.xn--o3cw4h`) จึงส่งได้แม้ server ไม่มี SMTPUTF8 —
    เหลือแค่ local part นอก ASCII ที่ต้องใช้ SMTPUTF8. `ore-core/src/address/idna.rs` ทำ UTS #46 ToASCII แบบที่ browser ทำ
    (non-transitional, `CheckHyphens` `CheckBidi` `CheckJoiners` `UseSTD3ASCIIRules` `VerifyDnsLength`): map + NFC และ
    status ของ IDNA mapping table จาก `icu_normalizer::uts46`, mark/bidi/joining type จาก `icu_properties`, กฎ joiner
    RFC 5892 Appendix A, bidi rule RFC 5893 §2, A-label ที่พิมพ์มาถูก decode แล้วตรวจแบบเดียวกัน, Punycode RFC 3492
    (`idna/punycode.rs`). ฝั่งอ่านไม่แปลง `xn--` กลับ (กัน homograph) และ `same_email` ถือว่ารูป U-label กับ A-label
    เป็นที่อยู่เดียวกัน
- **ที่อยู่ที่คนพิมพ์และที่ header เขียน** (`ore-core/src/address/list.rs`) อ่านด้วยตัวเดียวกัน กฎสองข้อ: ไม่มีใครหายไปโดยไม่เห็น และไม่มีที่อยู่ที่ไม่มี server ไหนรับ
  - `"`, `(` หรือ `<` ที่ไม่มีตัวปิดไม่ครอบอะไร (`outside_quotes`): ถ้าครอบไปจนจบ ทุกคนที่ชื่ออยู่หลังมันจะหาย. `<` ที่ไม่ปิด = คนนั้นอ่านไม่ออกคนเดียว
  - สิ่งที่ติดมาจากที่ copy ถูกตัด (`clean_email`): quote ที่ครอบ, `mailto:`, จุดจบประโยคหลังโดเมน, ตัวบอกทิศและช่องว่างที่มองไม่เห็น
  - `is_envelope_path` ตัดสินว่าส่งได้ไหมก่อนถาม server; ไม่ผ่าน → draft ไม่ส่ง (`Unsendable::Unreadable`) และไม่เป็นคนใน people. ชื่อโดเมน: label ตามกฎ DNS
    (ว่าง, ขึ้นต้นหรือลงท้ายด้วย `-`, ยาวเกิน = ไม่ใช่), นอก ASCII ต้องผ่าน IDNA, หรือ `[192.0.2.1]`. ที่มีจริงแต่ผิดมาตรฐานรับ: `_` ในโดเมน (Postfix รับ), จุดท้ายหรือจุดติดกันใน
    local part (docomo, au เคยแจก), local part เกิน 64 ตัว (ที่อยู่สำหรับตอบ notification). ตัวที่ต้องอยู่ใน quote (`,` `:` `@` …) อยู่นอก quote ไม่ได้
- **`mailto:`** อ่านได้แค่ to/cc/bcc/subject/body: link มาจากเว็บไหนก็ได้ จึงทำได้แค่เติม composer
- **Document:** `document::of_body(&Body)` อ่าน HTML (หรือ text เมื่อไม่มี HTML) เป็น `ore_core::Document` — ดู [Document](document.md)
