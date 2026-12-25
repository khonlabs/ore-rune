---
sources:
  - crates/ore-core/src/compose.rs
  - crates/ore-core/src/subject.rs
  - crates/ore-mime/src/enclosing.rs
  - features/composer/src/left_out.rs
---

# ตอบและส่งต่อ (`ore_core::{compose, subject}`, `ore_mime::enclosing`)

เกี่ยวข้อง: [Draft ที่เขียนที่อื่น](drafts-elsewhere.md), [เขียนเมล: เนื้อหาและ draft](drafts.md), [Composer](composer.md) (ที่ของคำตอบ, เปลี่ยนชนิด), [ส่งเมล](sending.md)

คำตอบเริ่มจาก `compose::answer(store, original, text, Answer, zone)` → `Prefill` (ค่าล้วน) ตามกติกาที่ mail client ใช้ร่วมกัน โดยถือ Gmail เป็นหลัก:
คำตอบที่ถึงผิดคน หรือไปจาก address ที่ผู้รับไม่รู้จัก แก้คืนไม่ได้

## ถึงใคร จาก address ไหน

- "ตัวเอง" คือทุกแบบที่ mailbox เดียวกันถูกเขียน (`Account::owns`): `me+shop@` ของ Gmail, iCloud และ Microsoft, จุดใน
  address ของ gmail.com และ `@icloud.com` = `@me.com` = `@mac.com` ของ iCloud ไม่ทำให้เป็นคนอื่น — Reply All จึงไม่ cc กลับมาหาตัวเอง.
  outlook.com, hotmail.com และ live.com ไม่ใช่คู่กัน: ชื่อเดียวกันที่นั่นเป็นของคนอื่นได้. ส่งจากได้ไหม (`can_send_from`) ยังเทียบตรงตัว
- Reply ไปที่ Reply-To ไม่มีก็ผู้ส่ง; Reply-To ที่เป็น address ของผู้ใช้เองไม่นับ เพราะคำตอบถึงตัวเองไม่ถึงใคร. ตอบเมลของตัวเอง (`is_own`: From
  เป็น address ของ account หรือเป็น alias ที่ใช้ร่วมกันซึ่งเมลอยู่ใน Sent, และ Reply-To ไม่ได้ชี้ไปหาคนอื่น) ไปหาคนที่เมลนั้นไปถึงแทน (To ที่ไม่ใช่ตัวเอง
  ไม่มีก็ Cc). Reply All cc ทุกคนใน To และ Cc ที่เหลือ ไม่รวมตัวเองและไม่มีใครซ้ำ; ผู้ส่งที่ขอให้ตอบที่อื่นไม่ถูกเติม เหมือน Gmail.
  `Mail-Followup-To` และ `List-Post` ไม่อ่าน เพราะ Gmail และ Outlook ไม่อ่าน ผู้เขียนถึงกันจึงได้ผลเหมือนกัน
- ทุกคำตอบ รวมทั้ง Forward ส่งจาก address ที่เมลมาถึง แบบ Gmail (`compose::answers_from` → `Account::reply_sender`): เมลของตัวเองส่งจาก address เดิมที่ส่ง นอกนั้นคนแรกใน To/Cc ที่ account ส่งจากได้ หรือที่เป็น mailbox เดียวกับ address นั้น
  (`support+x@` → `support@`), ไม่มีคนไหนเลย (bcc, mailing list) → address ที่เมลใหม่ส่งจาก (`Account::default_sender`); quote ใต้ "On …, … wrote:"; References ต่อ conversation (เมลขยะ: แค่ตัวมันเอง ไม่ต่อ conversation
  ที่ขยะอ้าง)
- `text` ที่ quote คือ `ore_mime::text::quotable_text` (disk ทำใน `original`): text part หรือ HTML ที่ blockquote แต่ละชั้น
  เป็น `>` อีกตัว (`>> ` สองชั้น) — แบบเดียวกับที่ `compose::quote` ซ้อน quote เดิม (`> a` → `>> a`) คำตอบจึงเห็นว่าใครเขียน
  อะไรทุกชั้น ไม่ใช่ `body.plain` ที่ลบชั้นทิ้งไว้สำหรับค้น
- Forward ยังไม่มีผู้รับ พร้อม block "Forwarded message" และไฟล์ของเมล. อยู่ใน conversation เดิมแบบ Gmail:
  References เหมือน reply แต่ไม่มี In-Reply-To เพราะไม่ได้ตอบใคร เมลต้นทางจึงไม่ถูกทำเครื่องหมายว่าตอบแล้ว (`MailStore::mark_answered`)
- เมลต้นทางที่ไม่มี Message-ID เรียกชื่อไม่ได้: คำตอบอ้างได้แค่เมลก่อนหน้ามัน ไม่มีเลยก็เริ่ม conversation ใหม่
- หัวเรื่อง "Re:" / "Fwd:" ไม่ซ้อน (`ore_core::subject`): หัวเรื่องที่บอกอยู่แล้วว่าเป็นคำตอบไม่ว่าภาษาไหน (`AW:`, `ตอบ:`, `回复：`, `Re[2]:`)
  ไปตามเดิมทั้งบรรทัด. รายการคำเดียวกันตัดออกตอนเทียบว่าเป็น conversation เดียวกัน (`base_subject`)

## เมลต้นทางไปด้วยอย่างไร

- เมลต้นทางไม่อยู่ในกล่องพิมพ์: `Prefill::enclosure` = `Enclosure { kind: Forward | Quote, head, said, html, images }` แบบ
  Gmail — `head` คือบรรทัด "On …, … wrote:" หรือ block "Forwarded message", `said` คือ text ที่ quote ได้, `html` คือ HTML
  เดิมที่ปลอดภัยจะห่อ (`ore_mime::enclosing::enclosable`: หน้าจาก `document::enclosed` กับ style ของมันที่จำกัดอยู่ในหน้านั้น,
  `cid:` เป็น id ปกติ, รูปที่ Ore วางไว้แทนไฟล์แนบไม่ติดไปอีกครั้งเมื่อไฟล์นั้นไปกับ forward อยู่แล้ว; `None` = ไปเป็น text) และ
  `images` คือรูป inline ที่หน้านั้นอ้างจริง (disk เปลี่ยนชื่อเป็น id เดียวกับที่หน้าเรียก). composer แสดง Forward ใต้ข้อความทันที, Quote หลัง "…" (`composer-{n}-quoted`)
  พร้อม "Remove Quoted Text"; `Enclosure::text()` คือรูป text ของมัน (`> ` ทีละบรรทัดสำหรับ Quote). เมลที่เขียนเป็น HTML
  แสดงตามที่มันถูกเขียน: `Dock::enclosures()` คือที่ composer แสดงอยู่, app อ่านมันเป็น `Document` แบบ body ของ reader
  (`app/bodies/enclosed.rs`: สั้นอ่านบน frame, ยาวบน worker; รูปที่มันพกมา และรูปบนเว็บเมื่อผู้ใช้ตั้งให้โหลดเอง) แล้ว
  composer วาดด้วย `ore_page` (`composer-{n}-enclosed-body`, ลิงก์เป็นแค่คำ); ระหว่างอ่านแสดงแค่ head ไม่แสดง text แล้วเปลี่ยน
- **Forward พาทุกอย่างของต้นทางไป หรือบอกว่าขาดอะไร** (`Reads::Forwarded` → `Original`):
  - ไฟล์ที่ไม่อยู่ที่นี่ถูกขอจาก server ก่อน composer เริ่ม ทุกผู้ให้บริการทางเดียวกัน (`Originals`: ขอเมลทั้งฉบับหนึ่งครั้งแล้วอ่านใหม่).
    Outlook ไม่บอกชื่อไฟล์จนกว่าจะได้เมลทั้งฉบับ (`Attachments::Unlisted`) จึงถือว่ายังไม่ครบแม้ไม่มีชื่อให้หา (`Missing::Unnamed`)
  - ไฟล์ไปใต้ชื่อที่ผู้ส่งตั้ง (`Attachment::sent_name`) ไม่ใช่ชื่อที่ disk เครื่องนี้รับได้: ชื่อไทยยาว ๆ เกินที่ disk นับเป็น byte ก็ยังครบ
  - รูปที่หน้าแสดงอยู่ แต่หน้านั้นไปด้วยไม่ได้ (ซ้อนลึกเกิน ไปเป็น text) → ไปเป็นไฟล์แนบใต้ชื่อของมัน (`Keeper::original`)
  - ยังขาดอยู่ → "Forward Incomplete" ตอนเริ่ม และ Send ถามอีกครั้ง เพราะผู้รับดูไม่ออกว่ามีอะไรหาย. ที่ขาดอยู่กับ draft (`Draft::left_out`)
    จึงถูกถามไม่ว่าส่งจากไหนและเมื่อไร ([ถามก่อนส่ง](drafts.md))
- ส่ง: `OutgoingMessage::plain()` = ข้อความของผู้ใช้ + `Enclosure::text()`; HTML = ข้อความของผู้ใช้ (`html` หรือ
  `formatted::html`) ตามด้วย `div.gmail_quote` (head แล้ว HTML เดิม, ใน `blockquote.gmail_quote` เมื่อเป็น Quote) และรูปที่
  HTML อ้างจริงเป็น multipart/related — ผู้รับเห็นเมลต้นทางตามที่มันถูกเขียน ไม่ใช่แค่ text. style ของเมลที่ห่ออยู่ใน `<head>` ของ
  เมลที่ไป ไม่ใช่กลางเนื้อความ: Gmail อ่านแต่ที่นั่น และทีละ sheet ต่อ `<style>` ตามที่ผู้ส่งวาง (`Enclosed::sheets`) เพราะ Gmail ทิ้ง
  `<style>` ที่ใหญ่เกินราว 8 KB ทั้งอัน รวมเป็นอันเดียวแล้วหายหมด. ช่องว่างติดกัน เยื้องต้นบรรทัด
  ท้ายบรรทัด และ tab ของผู้ใช้อยู่ครบใน HTML (`linkify::line_into`: `&nbsp;` แบบ Gmail) จึงรู้จัก `-- ` เหนือ signature ใน draft ที่เปิดต่อจากเครื่องอื่น และที่อยู่ที่พิมพ์ไว้เป็นลิงก์ทั้งอันแม้บางส่วนมี
  รูปแบบ
