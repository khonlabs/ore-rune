---
sources:
  - crates/ore-mime/src/layout.rs
  - crates/ore-mime/src/part.rs
  - crates/ore-mime/src/packed.rs
  - crates/ore-mime/src/tnef.rs
  - crates/ore-mime/src/cms.rs
  - crates/ore-mime/src/headers.rs
  - crates/ore-core/src/address/list.rs
  - crates/ore-core/src/address/comments.rs
  - crates/ore-mime/src/message.rs
  - crates/ore-mime/src/listing.rs
  - crates/ore-mime/src/encoded_word.rs
  - crates/ore-mime/src/transfer.rs
  - crates/ore-mime/src/charset.rs
  - crates/ore-core/src/charset.rs
---

# เมลที่ผู้ส่งเขียนผิด

เกี่ยวข้อง: [Mail format](format.md), [ไฟล์แนบ](attachments.md)

เมลจริงจำนวนมากไม่ตรง RFC: ระบบออกใบแจ้งหนี้, script, เครื่องสแกน, gateway ที่แก้เมลกลางทาง และ mailer ไทยรุ่นเก่า. หลักของ
Ore คือ **ไม่มี part ไหนหายไปโดยไม่มีอะไรบอก** — สิ่งที่แสดงเป็นเนื้อหาไม่ได้ต้องเป็นไฟล์ — และอ่านตามที่ผู้ส่งตั้งใจเมื่อเดาได้ทางเดียว.
หน้านี้จดว่าใครส่งอะไรผิด และทำไมจึงอ่านอย่างนั้น

## ไฟล์อยู่ผิดที่

- **ไฟล์ใน `multipart/alternative`** — Discourse ถึงมีนาคม 2020
  ([รายงาน](https://meta.discourse.org/t/email-notifications-incorrectly-assign-attachments-into-multipart-alternative/141844)),
  ระบบใบแจ้งหนี้ที่ Thunderbird ซ่อน PDF กับ XML ของมัน ([bug 1781943](https://bugzilla.mozilla.org/show_bug.cgi?id=1781943)) และ
  script จำนวนมาก. "version" จึงเป็นคุณสมบัติของ part ไม่ใช่ของที่ที่มันอยู่: มีแต่ `text/*` ที่ไม่มีชื่อและไม่ได้ส่งมาเป็น attachment
  ที่เป็น version ของข้อความ นอกนั้นเป็นไฟล์ (หรือรูปที่หน้าแสดงด้วย `cid:`) ทุกอย่าง. รูปในคำของ version ที่ไม่ได้แสดงก็เป็นไฟล์
- **`multipart/related` ที่รูปมาก่อนหน้า** — RFC 2387 ว่า part แรกคือ root ถ้าไม่มี `start` แต่ root ที่เป็นหน้าไม่ได้ไม่มีประโยชน์
  จึงใช้ part แรกที่เป็นหน้าได้
- **ของใน `related` ที่ไม่มี Content-ID** — HTML อ้างถึงไม่ได้ จึงเป็นไฟล์ตั้งแต่ตอน list ไม่ต้องรออ่าน HTML
- **รูปของหน้าที่ส่งเป็น `attachment`** — nodemailer 6 ทำอย่างนี้กับทุกรูปที่ฝัง. ก่อนอ่าน HTML มันเป็นไฟล์ อ่านแล้วจึงรู้ว่าหน้าแสดงมัน
  และไม่ list ([`Attachments::Read`](../storage/schema.md))
- **`multipart/appledouble`** (Mac, RFC 1740) — ไฟล์เดียวในสองครึ่งชื่อเดียวกัน ครึ่ง `application/applefile` เปิดที่ไหนไม่ได้นอกจาก Mac
  รุ่นเก่า จึงไม่ list
- **text ที่ทุก part มีชื่อ** — โค้ดที่ตั้งชื่อให้ทุก part (`setFileName` ของ JavaMail). text ที่มีชื่อคือไฟล์ เว้นแต่ทั้งเมลไม่มีข้อความอื่น: อ่านทั้ง
  tree อีกรอบเดียวโดยไม่สนชื่อ ไม่ตัดสินทีละชั้น ซึ่งจะเป็น exponential ในความลึก

## part ที่ไม่บอกว่าเป็นอะไร

`Content-Type` ที่ว่าง หรือไม่ใช่ `type/subtype` (`text`, `;;; charset`) อ่านเป็น `text/plain` เท่ากับไม่มี field นั้น
(RFC 2045 §5.2 แนะนำ) parameter ยังอยู่ ชื่อไฟล์จึงยังทำให้มันเป็นไฟล์. server บอกเรื่องนี้ก่อนอ่านเมลคนละแบบ: Cyrus ใส่ `TEXT/PLAIN` ให้
Dovecot ส่งคำว่าง (`"" ""`, `"text" ""`) ซึ่ง `ore-imap` อ่านเป็นอย่างเดียวกัน

## multipart ที่แยกไม่ออก

- **ไม่มี `boundary` หรือ body ไม่เคยมีมัน** (header ถูกตัด, gateway เขียน body ใหม่) — อ่าน body เป็น `text/plain` ซึ่งเป็น default ของ
  RFC 2045 §5.2: รก แต่อ่านได้ ดีกว่าหน้าเปล่า. `boundary` ที่ลงท้ายด้วยช่องว่างถูกตัดช่องว่าง เพราะ RFC 2046 §5.1.1 ห้ามอยู่แล้ว
- **ชั้นในกับชั้นนอกใช้ boundary เดียวกัน** (script เขียนเอง) — `--b--` แรกปิดชั้นใน ของหลังจากนั้นยังเป็นของชั้นนอก จึงอ่านต่อเมื่อเจอ
  `--b` อีก. epilogue จริงไม่มี `--b` อีก จึงยังถูกทิ้ง

## part ที่ห่อของอื่นไว้

server ไม่มองเข้าไปข้างใน ก่อนเปิดเมลจึง list ตัวห่อ อ่านเมลทั้งฉบับแล้วจึงเป็นไฟล์จริง (`packed::unpack` แทนตัวห่อด้วย multipart ของสิ่งที่อยู่
ข้างใน part id เป็น `2-1`, `2-2` ซึ่ง IMAP ไม่มี จึงไม่ชนกับของ server)

- **`winmail.dat`** (`application/ms-tnef`) — Outlook กับ Exchange ห่อไฟล์ทุกไฟล์ไว้ในรูปแบบของตัวเองเมื่อส่งเป็น Rich Text และแทบไม่มี
  app อื่นเปิดได้ ([Microsoft อธิบาย](https://learn.microsoft.com/exchange/mail-flow/content-conversion/tnef-conversion)). list ไฟล์ข้างในแทน
  และใช้ HTML หรือ text ในนั้นเมื่อเมลไม่มีข้อความอื่น. ตัว `winmail.dat` ยังอยู่ในรายการเมื่ออ่านไม่ได้ หรือมีของที่ Ore ไม่ได้อ่าน: OLE object,
  ไฟล์ที่เป็นแค่ link, เมลที่แนบมาข้างใน (ได้เฉพาะไฟล์ของมัน) และ Rich Text ที่ไม่มีข้อความอื่นบอกแทน. นัดหมายและ contact ที่อยู่ใน
  MAPI property ไม่ได้อ่าน. ไม่ตรวจ checksum เพราะตัวเขียนบางตัวเขียนผิด
- **`smime.p7m` ที่ sign แบบ opaque** — ตัวเมลอยู่ในลายเซ็น ไม่ได้อยู่ข้าง ๆ เมลจึงดูว่างเปล่า. อ่านเมลออกมาแสดง แต่ `smime.p7m` ยังเป็นไฟล์
  เพราะเป็นสิ่งเดียวที่บอกว่าเมล sign มา (Ore ไม่ตรวจลายเซ็น). ที่เข้ารหัสไว้ (`enveloped-data`) ต้องมี key จึงเป็นไฟล์ และ reader
  บอกแทนข้อความว่าเมลเข้ารหัสไว้ เช่นเดียวกับ PGP/MIME (`application/pgp-encrypted`, RFC 3156 §4)

ตัวห่อที่อยู่ในตัวห่ออีกทีไม่ถูกเปิด

## Header

- **comment `(…)`** อยู่ได้ทุกที่ที่มีช่องว่างได้ (RFC 5322 §3.2.2) — ใน `Date`, ระหว่าง parameter (`charset=us-ascii (Plain text)`) และในตัว
  address (`pete(his account)@x.test`) เอาออกก่อนอ่าน (`ore_core::without_comments`). ในชื่อคนเก็บไว้ เพราะคนเขียน `Ploy (Sales) <…>` ให้เห็น;
  ข้าง address เปล่ามันคือชื่อ. ที่ไม่ปิดไม่ใช่ comment. `filename=report (1).pdf` ที่ลืมคำพูดคือชื่อไฟล์ ไม่ใช่ comment
- **`To:`, `Cc:`, `Reply-To:` หรือ `References:` หลายอัน** — ผิด (RFC 5322 §3.6) แต่ script จำนวนมากเขียนหนึ่ง field ต่อหนึ่งคน จึงอ่านรวมกันตาม
  §4.5.3: อ่านแค่อันแรก Reply All จะลืมคนที่เหลือเงียบ ๆ. `From:` ใช้อันแรกอันเดียว: อันที่ server ตรวจและที่อื่นแสดง อันที่สองมักเป็นของปลอม
- **`From:` หลายคนใน field เดียว** (ถูกตาม RFC แต่หายาก) — แสดงว่ามาจากคนแรก และเมื่อไม่มี `Reply-To` คำตอบไปหาทุกคนที่เขียน (§3.6.2): `header_of` ใส่พวกเขาเป็น
  `reply_to`
- **บรรทัดที่พับกลาง id หรือ address** — ช่องว่างใน `<…>` ของ id และข้างจุดกับ `@` ของ address มาจากการพับ จึงเอาออก

## ชื่อไฟล์

- **Encoded word ใน parameter** — RFC 2047 §5 ห้าม แต่แทบทุก mailer ทำ รวมถึงตัด word กลางคำลง `filename*0`/`filename*1`,
  ห่อ word ไว้ใน `filename*=` ([Mozilla bug 193439](https://bugzilla.mozilla.org/show_bug.cgi?id=193439)) และเว้นวรรคใน word
  (`=?UTF-8?Q?my file.pdf?=`). จึงประกอบค่าให้ครบก่อนแล้วจึง decode ครั้งเดียว และในค่าของ parameter ช่องว่างไม่จบ word (ใน
  Subject ยังจบ: ข้อความธรรมดาที่มี `=?` จะถูกกิน)
- **ชื่อเป็น bytes ดิบใน TIS-620** (PHP, ระบบสำนักงาน, เครื่องสแกนไทยรุ่นเก่า) — ไม่มีอะไรบอก charset จึงเดาแบบข้อความที่ไม่มี label
  (ข้างล่าง). IMAP server ส่ง bytes ต่อมาใน BODYSTRUCTURE ตามเดิม `ore-imap` จึงเก็บค่าของ parameter เป็น bytes และ `imap/outline.rs` เป็นที่ decode
- **เครื่องหมายคำพูดไม่ปิด, มีอะไรต่อท้ายคำพูดที่ปิดแล้ว, ลืม `;`** — ชื่อจบที่คำพูดปิด ไม่งั้นที่ `;` ถัดไป
- **path ของ Windows** (`filename="C:\scans\a.pdf"` ไม่ escape) — `\` escape ได้แค่ `"` กับ `\` และชื่อคือส่วนสุดท้ายของ path
- **ชื่ออยู่ผิด header** — `filename` → `name` → `name` ใน Content-Disposition → `filename` ใน Content-Type
  (`part::sent_filename` ที่ทั้ง source, IMAP และ Gmail ใช้)
- **ไม่มีนามสกุล** ("invoice" เป็น `application/pdf`) — ระบบเลือก app จากนามสกุล จึงเติมของ type ให้
  (`file_risk::with_extension`). จุดในชื่อไทยมักเป็นคำย่อ ("บจก.สยาม") และในตัวเลขเป็นวันที่ ("12.2026") จึงนับเป็นนามสกุลเฉพาะ
  ASCII ที่มีตัวอักษร; นามสกุลที่ Ore ไม่รู้จักถูกปล่อยไว้

## ข้อความและ bytes

- **charset ผิดหรือไม่บอก** — `us-ascii` ในเมลแปลว่า "ไม่มีใครบอก". เดาที่เดียวสำหรับทุกอย่างที่ไม่มีใครบอก: header, เนื้อหา, ชื่อไฟล์ และไฟล์ข้อความ
  ที่ให้ผู้ช่วยอ่าน (`ore_core::charset::decode_unlabeled`): BOM บอกเองก่อน (เชื่อมากกว่า label ด้วย `utf-16` เฉย ๆ ไม่ได้บอกว่า byte ไหนมาก่อน),
  UTF-8 ถ้าใช่หรือเกือบใช่, ไทย (windows-874) เมื่อ bytes วางอย่างที่อักษรไทยวาง, ไม่งั้น windows-1252. ขีด, คำพูดโค้ง และ "…" ที่ Word
  ใส่เองอยู่ที่ byte เดียวกันในสองอันหลัง จึงไม่นับว่าเป็นหลักฐาน; เครื่องหมายตัวเดียวโดด ๆ ("©", "25°", "«") ก็ไม่นับ เพราะเป็น byte ของพยัญชนะไทย.
  `cp874`, `MS874`, `x-windows-874` (Java) และ `tis620` ไม่อยู่ใน WHATWG แต่เป็นไทย
- **บอกว่า Latin-1 ทั้งที่ไม่ใช่** — ค่าเริ่มต้นของ mailer ไทยรุ่นเก่าและ script PHP. เป็น UTF-8 ถ้าใช่ (UTF-8 ไม่เกิดโดยบังเอิญ), เป็นไทยเมื่อมีสระวรรณยุกต์
  อยู่ถูกที่ตั้งแต่สองตัว, ไม่งั้นตามที่บอก (`decode_latin`)
- **byte ที่ charset นั้นไม่มี** (อักษรที่ผู้ผลิตเติมเอง, byte ที่เสียกลางทาง) — เสียแค่ตัวนั้นเป็น U+FFFD ถ้าไม่เกินหนึ่งในแปดของตัวนอก ASCII;
  เกินนั้นคือ label ผิด จึงอ่านแบบไม่มี label. ISO-2022-JP เขียนด้วย byte ของ ASCII ล้วน จึงอ่านตามนั้นเสมอ และการสลับชุดอักษรที่ไม่มีอะไรคั่น
  (รอยต่อของ encoded word ที่ต่อกัน) ถูกตัดออก เพราะ decoder แบบ browser ถือว่าผิด
- **`Content-Transfer-Encoding: base64;`** หรือมีคำพูดหรือ comment — อ่านคำแรก
- **ข้อความใต้ base64** — scanner และ mailing list ต่อท้ายใต้ไฟล์. หลัง `=` แรก บรรทัดที่ไม่ใช่ base64 ล้วนจบไฟล์. base64 ที่ไม่มี
  padding แยกจากคำต่อท้ายไม่ได้

## ที่ยังไม่อ่าน

- uuencode ในข้อความ (`begin 644 …`) แสดงเป็นข้อความ
- `smime.p7s` และ `signature.asc` ยังเป็นไฟล์ ด้วยเหตุผลเดียวกับ `smime.p7m`
