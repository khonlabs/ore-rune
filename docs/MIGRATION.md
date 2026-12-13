# Migration: Ore (SwiftUI) → Ore (Rune)

แผนย้าย Ore จาก [khonlabs/Ore](https://github.com/khonlabs/Ore) (SwiftUI, macOS) มาเป็น Rust บน
[Rune](https://github.com/anomalyco/rune) ทีละ feature โดยไม่ยึดโครงสร้างเดิม: ทุก feature ออกแบบใหม่ให้
ง่าย ทดสอบได้ และขยายได้ แต่พฤติกรรมที่ผู้ใช้เห็นต้องครบเท่าเดิม (หรือดีกว่า)

สถานะ: ✅ เสร็จ · 🚧 กำลังทำ · ⬜ ยังไม่เริ่ม · `[~]` ทำแล้วบางส่วน (ส่วนที่เหลือเขียนไว้ท้ายข้อ)

## หลักการที่ใช้ทุก milestone

- **Local-first**: UI อ่านจาก `MailStore` ในหน่วยความจำ (O(1) ต่อแถว) เท่านั้น; disk และ network อยู่นอก UI thread
- **Intent ไม่ใช่ mechanics**: UI ส่ง `MailIntent` → store ทำ optimistic change + คืน `Undo`
- **Store จดว่าอะไรเปลี่ยน**: `MailStore::take_changes` คืน `Changes` (แต่ละ record ตามที่เป็นอยู่ตอนนี้) ให้ disk
  thread เขียนเฉพาะส่วนนั้น; เปลี่ยนหลายครั้งใน frame เดียวเขียนครั้งเดียว
- **State machine ชัดเจน** สำหรับทุกอย่างที่มี phase (sync, outbox, composer, search, undo window)
- **Provider ไม่รู้จัก store, feature ไม่รู้จัก provider**: ภาษากลางคือ `ChangeSet` และ RFC 5322

## M1 — Mail domain (`crates/ore-core`) ✅

- [x] Account (provider, folders หรือ labels, address, display name, nickname, aliases, signature, reply sender)
- [x] Mailbox ต่อ account: role (Inbox, Flagged, Important, Drafts, Sent, Archive, All Mail, Junk, Trash, Custom), path ซ้อนกัน; role ที่ derived (Flagged, All Mail) ไม่มีใคร file เข้าไปได้
- [x] Message: from/to/cc/bcc/reply-to, Message-ID/In-Reply-To/References, flags (read, flagged, answered, forwarded, draft), อยู่ได้หลาย mailbox (label), attachments metadata; `Body` (text, html, plain) โหลดแยก
- [x] Threads (conversation) จาก provider hint + Message-ID/References ภายใต้ subject เดียวกัน; junk เข้า conversation ด้วย references ไม่ได้; reply ที่มาก่อน parent รวมครึ่งสองฝั่งเมื่อ parent มาถึง
- [x] Scope ของรายการ: All Inboxes, Flagged, All Sent, All Mail, mailbox เดียว — index แบบ incremental (ใหม่สุดก่อน + unread count) ไม่ scan ทั้ง mailbox
- [x] Batch intents: read, flag, archive, trash, junk, move to inbox, move, labels, delete forever — ตรวจทุกข้อความก่อนเปลี่ยน (ล้มหนึ่ง = ไม่เปลี่ยนเลย) และคืน `Undo` ที่ย้อนเฉพาะสิ่งที่ intent นั้นทำ
- [x] Search query: คำ, "วลี", -ไม่เอา, OR, from: to: cc: bcc: subject: filename: has:attachment is:unread/read/flagged/starred in: label: larger:/smaller: after:/before: (รวมปี พ.ศ.) newer_than:/older_than:
- [x] Search ในหน่วยความจำ (`Matcher`, `MailStore::search`): ไม่สนตัวพิมพ์/วรรณยุกต์ละติน, prefix จากต้นคำ, ไทยหาได้กลางคำ, `word_ranges` สำหรับ highlight

## M2 — MIME (`crates/ore-mime`) ✅

- [x] Parser RFC 5322/2045/2047/2231: header folding (CRLF หรือ LF, CR เดี่ยวเป็นช่องว่าง), encoded words (คำที่ตัดกลางตัวอักษรต่อกันได้), address lists + groups, message ids + References (เก็บ root กับ 61 ตัวล่าสุด), params (continuations, charset)
- [x] Transfer encodings: quoted-printable, base64 (รวม base64url ของ Gmail, base64 ที่พังครึ่งทาง), นับขนาดหลัง decode โดยไม่ decode; charsets รวม TIS-620/windows-874 และ UTF-8 ที่ไม่มี label หรือ label ผิด (header ที่เป็น TIS-620 ดิบอ่านทีละบรรทัด)
- [x] MIME tree ที่ยืม body จาก bytes (ไม่ copy ไฟล์แนบ), จำกัด 24 ชั้น / 1,000 part
- [x] Body layout ใช้ร่วมทุก provider (`Outline`): alternative เลือก version สุดท้ายที่แสดงได้, related (`start`, cid:), mixed แสดงทุกส่วนตามลำดับรวมข้อความหลังรูปหรือไฟล์, invitation เป็นไฟล์เสมอ, cid: แสดงได้เฉพาะรูป
- [x] Plain text จาก HTML (scanner รอบเดียว, entity ครบ 253 ชื่อ, `>` ตามชั้น blockquote สำหรับ quote ที่คำตอบและ forward ของเมลที่มีแต่ HTML ใช้ — `>> ` สองชั้น แบบเดียวกับที่ quote ซ้อน), preview (ข้าม quote, หยุดที่ "On … wrote:"), วันที่ RFC 5322, linkify
- [x] `ParsedMessage::content()` → `Body` + preview + attachments ที่ชื่อไฟล์ sanitize แล้ว (ไม่มีชื่อ → ตั้งตามชนิด เช่น `invite.ics`); `HeaderSummary::of_message` อ่านแค่ header block
- [x] Builder: draft (มี Bcc + `X-Ore-Draft-ID`) / transmission, attachments (RFC 2231, `message/*` แบบ 7bit), Bcc สำหรับสำเนาผู้ส่ง, deterministic จาก `Stamp`; ค่าจากเมลขาเข้าลง header ไม่ได้ทั้ง line break และเกิน 998 octets
- [x] `mailto:` (RFC 6068) → `Prefill`: อ่านแค่ to/cc/bcc/subject/body, field ที่มี control character ถูกทิ้งทั้ง field
- [x] type ฝั่งส่งใน `ore-core`: `OutgoingMessage`, `OutgoingAttachment`, `Envelope`, `DraftId`, `Prefill`

ย้ายไปอยู่กับ milestone ที่ใช้: reply/forward (ผู้รับ, References, quote ทุกบรรทัด) และ signature → M5 Composer;
ความเสี่ยงของไฟล์แนบ → M5 Reader; ลิงก์ที่เขียนเป็นข้อความใน HTML → M3; แยกไฟล์แนบใหญ่ออกจากข้อความ (Graph) → M6

## M3 — เนื้อหาเมล (HTML → Rune) ✅

- [x] `Document` ใน `ore-core`: block + styled text + ลิงก์ (`Href` web/mail เท่านั้น) + ตาราง source ของรูป
- [x] HTML → `Document` (`ore_mime::document`): tokenizer + CSS ที่จำเป็น, ไม่มี script/style/ของที่ซ่อน, linear ใน
  ขนาด input, จำกัด nesting 16 / คอลัมน์ 12 / รูป 256 source; text part → `Document` (quote `>` เป็น blockquote)
- [x] Renderer ใน reader: ย่อหน้า, หัวข้อ, หนา/เอียง/ขีดเส้นใต้/ขีดฆ่า/code, ลิงก์, รายการ (copy พร้อม marker),
  blockquote, pre (เลื่อนแนวนอน), ตารางข้อมูล, รูป cid:/data:/เว็บ ตามขนาดที่หน้ากำหนด, select ได้ทั้งหน้า
- [x] Remote content: อนุญาตทีละข้อความ (ปุ่ม Load Images), http → https, fetch ทีละไม่เกิน 4, HTTPS เท่านั้น,
  ไม่เกิน 8 MB / 30 s, ไม่ส่ง cookie หรือ referrer (`crates/ore-net`)
- [x] Link risk: ลิงก์ที่ข้อความกับปลายทางไม่ตรงกัน, มี user name, IDN, หรือ IP ตรง ๆ → dialog บอกปลายทางจริงก่อนเปิด
- [x] web address ที่เขียนเป็นข้อความใน HTML (ไม่ได้ทำเป็นลิงก์) เปิดได้เหมือนใน text part
- [x] body ที่ประกอบจากหลาย part (`Layout::body` ต่อกันตามลำดับ) แสดงเป็นหน้าเดียว
- [x] อ่าน body ยาวบน worker (สั้นอ่านทันทีใน frame ที่เปิด), decode รูปบน image worker ภายใต้ขีดจำกัดขนาด

ย้ายไปอยู่กับ milestone ที่ใช้: `mailto:` เปิดใน Composer ของ Ore (ตอนนี้ส่งให้ mail app ของระบบ) และค่าเริ่มต้นของ
remote content (โหลดเสมอ / ไม่โหลดใน Junk) → M5 Composer และ Settings › Reading

## M4 — Persistence (`crates/ore-store`, `app/disk`) ✅

- [x] SQLite ไฟล์เดียว (WAL) บน disk thread ของมันเอง, `MailStore::take_changes` → `Changes` เขียนแบบ write-behind
  (save ที่ล้มเก็บไว้ merge กับครั้งถัดไป), schema เป็น migration ทีละ version (V1–V5)
- [x] เปิดเมลบน disk thread (หน้าต่างว่างไว้ระหว่างนั้น), body และไฟล์แนบอ่านตามต้องการ (ไฟล์ใหญ่อ่านทีละช่วง)
- [x] FTS5: คำที่ fold แล้ว + ไทยแบบ trigram (หาคำไทยในคำยาวได้), excerpt รอบคำที่เจอ
- [x] เปิดไฟล์ไม่ได้ → บอกเหตุผล, Try Again, Start Over… (ย้ายไฟล์ไป Backups ไม่ลบ)
- [x] drafts (V4) และ outbox (V5) บน disk

## M5 — Mail UI ✅

- [x] Sidebar: smart mailboxes (ลากเรียงได้, จำไว้), All Sent เมื่อมีสอง account ขึ้นไป, account ปิด/เปิดได้ (จำไว้),
  folder ซ้อน, unread badge (Flagged นับที่ flag), Outbox และปุ่ม Settings ที่ footer; ลำดับ account เรียงใน
  Settings › Accounts — ปุ่ม Add Account มากับ M6 (ข้างปุ่ม Settings ที่ footer)
- [x] Message list: เลือกหลายแถว, คีย์ลัด, วันที่, empty/loading states, Load Older (M6)
- [x] Reader: conversation cards, header เต็ม, เนื้อหา, attachments (save/open + เตือนไฟล์เสี่ยง), action bar, Move to…,
  หลายข้อความ, context menu ของแถว
- [x] Notice + Undo (archive/trash/move/send), error ที่ dismiss ได้
- [x] Search: ช่องค้น, scope bar (All Mail / mailbox นี้), highlight คำที่ match — ค้นบน server มากับ M6
- [x] Composer: เปิดจาก `mailto:` (ในเมลและจากระบบ), To/Cc/Bcc, From (aliases), subject, signature, attachments,
  drafts (autosave, draft ที่เขียนที่อื่น), Undo Send, Outbox (ลองใหม่, ส่งไม่ได้, อาจส่งไปแล้ว) — เขียนเป็น plain text
  แบบ Ore เดิม (ไม่มี rich text และไม่มี autocomplete ผู้รับ; การแนะนำคนที่เคยติดต่อของเดิมใช้กับแขกของนัดหมาย — อยู่ใน editor ของปฏิทิน)
- [x] Reply / Reply All / Forward: ผู้รับ (รวมการ follow up เมลที่ตัวเองส่ง), From ตาม address ที่เมลถูกส่งถึง,
  References, quote ทุกบรรทัด, forward ทั้งฉบับพร้อมไฟล์แนบ
- [x] Settings (gear ที่ footer, ⌘,): General — Theme (System/Light/Dark), Load remote content (ไม่โหลดใน Junk เสมอ),
  Undo send delay (ปิด, 5–30 s); Accounts — ลำดับ (ลาก หรือ ⌥↑/⌥↓), ชื่อใน sidebar, ชื่อผู้ส่ง, aliases (ตรวจว่าเป็น
  address), signature, ลบ account (ถามก่อน บอกสิ่งที่มีแค่ในเครื่องนี้ที่จะหายไป); Shortcuts — จำไว้ข้าม launch —
  Dock/Taskbar นับเมลที่ยังไม่อ่าน (เปิด/ปิดได้) — Notifications ไปกับ M6 (มาพร้อมเมลใหม่จาก sync); สถานะการเชื่อมต่อ
  ของ account มากับ M6; aliases ของ account Gmail อ่านจาก Gmail (แก้ที่นี่ไม่ได้: แสดงแบบอ่านอย่างเดียว)
- [x] Shortcuts: single-key แบบ Gmail (+ c เขียนใหม่) ทำงานแม้ใช้ input source ไทย ปิดได้ใน Settings, ⌘ chords, ⌫/⌦;
  หน้า Shortcuts แสดงทุกคีย์จากตารางเดียวกับที่ใช้อ่านคีย์และ tooltip (`ore_ui::keys`) — แทนการเลือก layout (Ore/Gmail)
  ด้วยชุดเดียวแบบ Gmail ที่เปิด/ปิดได้; chord แบบ Apple Mail (⌃⌘A, ⇧⌘J, ⇧⌘U/⌥⌘U, ⇧⌘L, ⌥⌘→/⌥⌘← …)
- [x] Menu bar ของ Mac: ทุกคำสั่งพร้อมคีย์จากตารางเดียวกัน (File, Edit, View, Message), ชื่อและ enabled ตาม state
- [x] ขนาดตัวอักษรของเนื้อหาเมล: View › Bigger Text / Smaller Text / Actual Size (⌘+ หรือ ⌘=, ⌘-, ⌘0) ทีละขั้น
  80–200 % จำไว้ข้าม launch; โตเฉพาะตัวอักษร รูปและระยะระหว่างย่อหน้าคงเดิม จดหมายข่าวที่จัดเป็นคอลัมน์จึงยังพอดี
- [x] จำนวนเมลที่ยังไม่อ่านบนไอคอนใน Dock (Mac) / taskbar (Windows)
- [x] `mailto:` เปิดใน Ore — ปิด Settings ก่อน composer เปิด (0.0.10), เขียนจาก account ของ mailbox ที่แสดงอยู่เหมือน New
  Message, และตอนเปิดเมลไม่ได้บอกว่าเปิดลิงก์ไม่ได้แทนการทิ้งเงียบ ๆ; Settings › General › Default mail app (Mac): บอก app ที่เปิดลิงก์อีเมลจาก Launch Services
  (อ่านใหม่ทุกครั้งที่เห็นและเมื่อกลับมาหน้าสุด) + Make Ore Default — Windows/Linux ตั้งในระบบ จนกว่าจะมี installer
  ที่ลงทะเบียน Ore (Rune ถามไม่ได้ว่า app ไหนเปิดลิงก์); notifications เมลใหม่ + actions → M6

## M6 — Sync + providers ✅

- [x] Sync model: ชื่อบน server (เมล, mailbox) + cursor ต่อ scope; `ChangeSet` apply ทั้งชุดพร้อม cursor (server ชนะ);
  รายการ mailbox จาก server (เปลี่ยนชื่อ/role, หาย, เมลที่อยู่ที่นี่ที่เดียวไม่หาย); บน disk (schema V6)
- [x] สิ่งที่ขอ server (local-first): แสดง = server ⊕ request ⊕ การเปลี่ยนที่รอ; hold 5 s ให้ Undo ไม่ถึง server, undo หลังขอ
  = ขอเปลี่ยนกลับ, รวมเมลที่ขออย่างเดียวกันเป็น call เดียว, ลองใหม่ทีหลัง, ปฏิเสธ = rollback, ชื่อใหม่หลังย้าย, ลบถาวร
  ไม่กลับมาระหว่างรอ; บน disk (schema V7) — ขอใหม่เป็น retry เมื่อเปิด Ore
- [x] `Session` (ore-sync): สิ่งที่ Ore ขอ server ทุกชนิด — mailbox, scope, change set ทีละชุด, ทำ call, อ่านกลับ
- [x] Coordinator ต่อ account (state machine ล้วน): full pass, request ไปก่อนงานถัดไป, list ใหม่เมื่อเจอ mailbox ที่ไม่รู้จัก,
  หยุดพักนานขึ้นเท่าตัว, รอ credential; `Syncing` ระหว่าง state machine กับ store; การลบที่ถูกปฏิเสธอ่านกลับ
- [x] Demo provider (in-memory server) สำหรับ dev/test
- [x] App รัน sync: worker ต่อ account, timer เดียว, Get Mail (⇧⌘N), ตื่นจาก sleep ลองใหม่, บอกสิ่งที่ server ปฏิเสธ
- [x] สถานะของ account ข้างชื่อใน sidebar: กำลังเช็ก (เมื่อนานพอให้เห็น), ออฟไลน์, รอ server, sign in ไม่ผ่าน, ล้ม พร้อมเหตุผล
- [x] Body จาก server: ดาวน์โหลดเมื่อเปิด (worker แยกจาก sync), ดึงเมลใหม่ล่วงหน้า (Inbox ก่อน), บอกเหตุผล + Try Again
- [x] ตอบหรือ forward เมลที่ body ยังอยู่บน server: ดาวน์โหลดก่อน (composer รอ) แล้ว quote ทั้งฉบับ + ไฟล์ (รวมไฟล์ที่ server
  ไม่ list เช่น Outlook); server ให้ไม่ได้ → เริ่มจาก preview และบอกว่าไม่ครบ — เหมือน `MailEngine.original` ของ Ore เดิม
- [x] demo account ที่ sync: `--demo` เพิ่ม account "Demo" ที่ sync กับ server ใน memory (เมลตัวอย่างเป็น RFC 5322
  ทั้งฉบับ, list จาก source เดียวกัน), scene `demo-account` / `offline` / `sign-in`
- [x] ส่งผ่าน `Transport` ของแต่ละ account (ore-sync): server เก็บสำเนาใน Sent แล้ว sync นำมาแทนฉบับที่ file ไว้ตอนส่ง
  (ตาม Message-ID), ไม่ลองส่งระหว่างที่ account รอ sign-in, server ไม่รับ credentials → account ตรวจใหม่; demo server ส่งได้
  (เก็บใน Sent, ส่งถึงตัวเองเข้า Inbox)
- [x] Drafts sync: draft ที่เขียนที่นี่ขึ้น Drafts บน server (`HOLD` หลัง save ล่าสุด, ทีละ save แทนสำเนาเดิม, ระหว่างทาง draft ที่นี่
  ชนะ, server ไม่ยอมเก็บ → บอกผู้ใช้), draft จาก server แก้ต่อได้และ save แทนสำเนานั้น, ทิ้ง/ส่งที่นี่ลบจาก server, ลบที่อื่น
  ลบจากที่นี่; สำเนาที่ upload ไม่รู้ผลทิ้งไว้หาเจอด้วย `X-Ore-Draft-ID`; upload บน disk (V8); demo server เก็บ draft
- [x] IMAP/SMTP (TLS, STARTTLS, IDLE, CONDSTORE) + preset iCloud
  - [x] connection ไป mail server (`ore_net::stream`): TLS ตั้งแต่ byte แรกหรือหลัง STARTTLS, cert แบบ browser ของ OS
  - [x] IMAP client (`ore-imap`): response ทั้งก้อนพร้อม literal, literal รอหรือไม่รอ (LITERAL+/-), STARTTLS ที่ลอกไม่ได้,
    sign in เฉพาะ connection ที่เข้ารหัส, LIST (SPECIAL-USE), SELECT (CONDSTORE), UID SEARCH/FETCH (CHANGEDSINCE)/STORE/MOVE/
    EXPUNGE, APPEND (APPENDUID), BODYSTRUCTURE
  - [x] list เมลก่อนอ่านทั้งฉบับ (`ore_mime::listing`): header block + โครง MIME ให้ผู้คน หัวข้อ และไฟล์แนบ (ตาม part id
    เดียวกับที่อ่านทั้งฉบับ), preview จากต้นของ text part ที่ตัดตรงไหนก็ได้ (ตัวอักษร/escape/tag/`<style>` ที่ขาดไม่โผล่)
  - [x] SMTP client (`ore-smtp`): STARTTLS, AUTH PLAIN/LOGIN เฉพาะ connection ที่เข้ารหัส, ตรวจก่อนส่ง (address, SIZE,
    SMTPUTF8), ผู้รับถูกปฏิเสธ = ไม่ส่งถึงใคร, รอคำตอบหลังข้อความ 10 นาที, ไม่มีคำตอบ = อาจส่งไปแล้ว
  - [x] server ของ account (`Provider::Icloud(Servers)` / `Imap(Servers)`: host, port, TLS หรือ STARTTLS, username ต่อ
    server; preset iCloud) บน disk (V9)
  - [x] session IMAP (`ore_sync::imap`): mailbox ตาม SPECIAL-USE, list ใหม่สุดก่อนทีละ 50 (200 ฉบับแรก), flag ตั้งแต่
    mod-sequence (CONDSTORE), เมลที่หาย, mailbox ที่ได้เลขใหม่, ย้าย (MOVE หรือ COPY ที่ลองซ้ำไม่ copy ซ้ำ), ชื่อใหม่จาก COPYUID,
    draft (APPENDUID หรือหาด้วย Message-ID), connection ที่ server ตัดทำใหม่; test กับ IMAP server ใน memory
  - [x] transport SMTP + สำเนาใน Sent (`ore-sync`): connection ใหม่ต่อฉบับ, 4xx ลองใหม่ทีหลัง, 5xx รอผู้ใช้, ไม่มีคำตอบหลัง
    ข้อความ = อาจส่งไปแล้ว; สำเนาใน Sent (มี Bcc) file ผ่าน IMAP หลังเมลไป เป็นงานที่ลองใหม่ได้และเก็บบน disk, หา Message-ID
    ก่อน APPEND ทุกครั้ง (file ครั้งเดียว), server ไม่รับ → ทิ้งพร้อมบอกผู้ใช้; test กับ SMTP และ IMAP server ใน memory
  - [x] app ไปถึง account iCloud/IMAP (`Providers::reaching`): session และ transport sign in ด้วยรหัสใน keychain ของระบบ,
    อ่านรหัสก่อนต่อ server (ไม่มีรหัส = รอผู้ใช้ sign in โดยไม่แตะ network); demo/scene/test ไปถึงแค่ demo server
  - [x] IDLE: watch ต่อ account บน connection ของตัวเอง (`ore_sync::Watch`): Inbox ถูก EXAMINE แล้ว IDLE ต่ออายุทุก 9 นาที,
    เมลมา/หาย/flag เปลี่ยนที่อื่น → อ่าน Inbox ทันทีใน pass สั้น (`Event::Pushed`, full pass ถัดไปยังถึงเวลาเดิม); เริ่มหลัง full pass
    แรกที่ไปถึง server, หยุดระหว่างหยุดพัก/รอ sign in, ล้มแล้วเริ่มใหม่หลัง full pass ถัดไป (ไม่วน), server ไม่มี IDLE → ไม่ watch
    อีก; หยุดจาก UI thread วางสาย connection ทันที (`HangUp`); demo server บอกการเปลี่ยนจากที่อื่นแบบเดียวกัน
- [x] รหัสผ่านของ account ในที่เก็บของระบบ (`ore-keychain`: keychain ของ macOS, Credential Manager, Secret Service;
  อ่านกลับหลังเขียน, ลืมเมื่อลบ account บน worker, demo/scene ใช้ใน memory)
- [x] Add Account: iCloud Mail (ที่อยู่ iCloud + app-specific password พร้อมลิงก์ไปสร้าง) หรือ Other Mail Server (IMAP และ
  SMTP: host, port, TLS/STARTTLS, username); ตรวจก่อนถาม server (ที่อยู่เต็ม, ไม่ซ้ำกับที่มี, host/port) แล้ว sign in IMAP และ
  SMTP ด้วย username ที่น่าจะใช่ทีละแบบ ก่อนเก็บรหัสใน keychain และเพิ่ม account (เริ่ม sync ทันที); server ไม่รับ → บอกว่า
  server ไหนพูดว่าอะไร, Cancel ระหว่าง sign in ไม่ทิ้งอะไรไว้ (รหัสที่เก็บไปแล้วถูกลืม); ทางเข้า: หน้า welcome เมื่อยังไม่มี
  account, ปุ่ม Add Account ที่ footer ของ sidebar, Settings › Accounts
- [x] Password Required: กุญแจข้างชื่อ account ที่ server ไม่รับรหัส (หรือไม่มีรหัส) กดเพื่อให้รหัสใหม่, หน้า account ใน
  Settings มีแถว Password; รหัสใหม่ sign in ก่อนเก็บ แล้ว account sync ต่อทันที
- [x] OAuth 2.0 PKCE (`ore-oauth`): หน้า sign in ใน browser ของผู้ใช้ + loopback `127.0.0.1` (RFC 8252), PKCE S256 + state
  สุ่ม, แลก/ต่อ/ยกเลิก token, `AccessTokens` แลกครั้งเดียวให้ทุก thread และจำ refresh token ที่ถูกปฏิเสธถาวร
- [x] Add Account › Gmail: ไม่ถามอะไร — Sign In with Google… เปิดหน้าของ Google ใน browser, sheet รอพร้อมลิงก์เปิดหน้าอีกครั้ง
  (browser เปิดไม่ได้ → บอกเหตุผลและให้เปิดเอง), Cancel หยุดรอทันที; Google บอกว่าใคร sign in → เก็บ refresh token ใน keychain
  แล้วเพิ่ม account (มีอยู่แล้ว → บอกและลืม token); Sign In Required ของ account Gmail เสนอ address ของมันก่อน และไม่รับ
  การ sign in เป็น account อื่น; client id เป็น configuration (`ORE_GOOGLE_CLIENT_ID`) ไม่มี → ไม่ offer Gmail — ต่างจากเดิม:
  Swift ใช้ redirect scheme ของ iOS/macOS client, ที่นี่ใช้ loopback ที่ทำงานเหมือนกันทุก platform
- [x] Add Account › Outlook: เหมือน Gmail บนหน้าของ Microsoft (Sign In with Microsoft…); ใครที่ sign in อ่านจาก `/me` ของ
  Microsoft Graph (address ของ mailbox, ไม่มีก็ใช้ชื่อ sign in) แทน `preferred_username` ใน ID token ที่อาจไม่ใช่ address;
  client id เป็น configuration (`ORE_MICROSOFT_CLIENT_ID`) ไม่มี → ไม่ offer Outlook. app registration ใน Microsoft Entra:
  public client (ไม่มี secret), account ทุกชนิด (authority `common`), redirect URI `http://127.0.0.1` ใต้ Mobile and desktop
  applications (ตรงกับ host ที่ Ore ฟัง; Microsoft ไม่ดู port ของ loopback ที่ Ore เปิดตอน sign in), delegated permission `User.Read`,
  `Mail.ReadWrite`, `Mail.Send`, `offline_access`
- [x] Gmail REST (history sync, labels, send-as aliases)
  - [x] session และ transport ของ Gmail (`ore_sync::gmail`, test กับ Gmail ใน memory): ทุก request มี access token (401 →
    แลกใหม่แล้วขออีกครั้ง), request หลายฉบับรวมเป็น batch ทีละ 20 (ฉบับที่ถูกจำกัดอัตราหรือล้มชั่วคราวขอเดี่ยวอีกครั้ง);
    label = mailbox (Inbox, Important, Sent, Drafts, Spam, Trash, label ของผู้ใช้ซ้อนด้วย `/`, Starred = Flagged ที่ตาม flag,
    All Mail), Unread/Starred = flag, category และ chat ไม่นับ; อ่านทั้ง account เป็น scope เดียว: ครั้งแรกจด history id แล้ว
    list 200 ฉบับใหม่สุดทีละ 50, ต่อจากนั้นอ่าน history (เมลมา, label เปลี่ยน, หาย; เมลที่ไม่มีที่นี่ถูก file ใหม่หรือออกจาก
    Spam/Trash → list), history ที่ Gmail ไม่เก็บแล้ว → อ่านใหม่ทั้ง account; เมลเก่าทีละ 50 ด้วย `before:`; เปลี่ยน flag/label
    ทีละ batch เป็นขั้น (ออกจาก Trash → label → เข้า Trash: Gmail ไม่รักษาลำดับใน batch), ลบถาวร = ใส่ Trash (scope
    `gmail.modify` ลบเองไม่ได้, Gmail ล้าง Trash ใน 30 วัน — เหมือนเดิม); draft อยู่ใน drafts ของ Gmail แทนสำเนาเดิม, reply
    (draft และที่ส่ง) เข้า conversation ของเมลที่ตอบ (หาด้วย Message-ID); ส่งผ่าน Gmail พร้อม Bcc, Gmail เก็บใน Sent เอง,
    คำตอบไม่มาหลังส่ง = อาจส่งไปแล้ว (`FetchError::Unanswered` แยกจาก connection ที่ต่อไม่ติด); ค้นด้วยคำค้นของ Gmail
    (`{a b}` = อันใดก็ได้, `filename:`, `has:attachment`, วันที่เป็นวินาที) ทั้ง account หรือทีละ label, เมลใหม่ที่ไม่มีที่นี่
    ปล่อยให้ sync
  - [x] app ไปถึง account Gmail (`Providers`: access token ชุดเดียวต่อ account จาก refresh token ใน keychain; copy ที่ไม่ได้
    เป็น client ของ Google เก็บ account Gmail ไว้ที่นี่อย่างเดียว); Gmail บอกการเปลี่ยนผ่าน Pub/Sub เท่านั้น จึงถาม history id
    ของ profile ทุก 45 s (request เล็กเดียว) และอ่านทั้ง account เมื่อมันเลยที่อ่านถึง — เหมือนเดิม; refresh token ที่ Google
    ไม่รับแล้ว → Sign In Required
  - [x] send-as aliases: อ่านจาก settings ของ Gmail พร้อม label ทุกครั้งที่ list (ชื่อ, Reply-To, ของคนเอง หรือ mailbox ที่ส่งในนาม;
    ที่ยังรอ verify ไม่นับ) แทน aliases ของ account; Settings แสดงแบบอ่านอย่างเดียวพร้อมบอกให้เพิ่มหรือ verify ที่ Gmail; ก่อน
    ส่งจาก address อื่นที่ไม่ใช่ของ account เองถามรายการอีกครั้ง — address ที่หายไปหรือรอ verify → ไม่ส่ง พร้อมบอกเหตุผล (Gmail
    จะส่งในนาม address หลักแทนเงียบ ๆ), ถาม Gmail ไม่ได้ → ลองใหม่ภายหลัง — เหมือนเดิม; ต่างจากเดิม: Swift อ่านวันละครั้งแยกจาก
    sync, ที่นี่มากับ list ของ sync (request เล็กเดียว) จึงตามทันที่เปลี่ยนใน Gmail เร็วกว่าและไม่มีตัวจับเวลาแยก
- [x] เมลจาก server ที่อธิบาย MIME tree ไม่ได้ (Microsoft Graph): แถวรู้แค่ว่ามีไฟล์ (`Attachments::Unlisted`), เปิดอ่านแล้ว
  list ไฟล์จากเมลทั้งฉบับและเก็บไว้ (V12); ดึงล่วงหน้าข้ามเมลที่มีไฟล์ไม่รู้ขนาด
- [x] Microsoft Graph (`ore_sync::graph`, test กับ Outlook ใน memory): ทุก request มี access token และขอ id ที่ไม่เปลี่ยนเมื่อเมล
  ย้าย, request หลายฉบับรวมเป็น JSON batch ทีละ 20 (ฉบับที่ Outlook ปัดไปก่อนขอใน batch ถัดไป); folder = mailbox (role จาก
  well-known name, Outbox และ Sync Issues ไม่นับ); อ่านทีละ folder: ครั้งแรก list 200 ฉบับใหม่สุดทีละ 50 แล้วอ่าน delta ของ folder
  เป็นรอบ (เมลมา, flag เปลี่ยน, ย้าย, หาย; draft อ่านใหม่ทั้งฉบับ), หลังรอบแรก sweep หาเมลที่ออกจาก folder ไปโดยไม่เห็น, รอบที่
  Graph ลืมแล้ว → เริ่มรอบแรกใหม่โดยไม่ลืมอะไร; เมลเก่าทีละ 50; flag แล้วย้ายทีละ batch, ลบถาวรด้วย `permanentDelete`; draft
  สร้างจาก source แทนสำเนาเดิม; ส่งจาก source พร้อม Bcc, Outlook เก็บใน Sent เอง; ข้อความใหญ่เกิน request เดียว (3 MB) → draft
  ที่ไม่มีไฟล์ + ไฟล์ทีละไฟล์ (ใหญ่ → upload session ทีละ 3.75 MiB) แล้วส่ง draft นั้น, ไฟล์ไปไม่ครบ → ลบ draft แล้วลองทั้งฉบับ
  ใหม่ภายหลัง (ก่อนลองลบ draft ที่ครั้งก่อนทิ้งไว้ตาม Message-ID); ค้นด้วย KQL (`$search`) ทั้ง account หรือทีละ folder, อ่าน/flag
  และวันที่ถึงวินาทีตรวจที่ hit (KQL ทำไม่ได้), เมลใหม่ที่ไม่มีที่นี่ปล่อยให้ sync; app ไปถึง account Outlook แบบ Gmail (access
  token ชุดเดียวต่อ account; copy ที่ไม่ได้เป็น client ของ Microsoft เก็บ account ไว้ที่นี่อย่างเดียว) — ต่างจากเดิม: Swift ถาม
  จำนวนเมลของ Inbox ทุก 45 s, ที่นี่ถามทุก folder ที่แสดงใน batch เดียว (ทีละ 20) จึงรู้ทันทีเมื่อเมลถูกอ่าน ย้าย หรือมาใน folder
  อื่นจากเครื่องอื่น; แยกไฟล์จาก source ที่สร้างแล้ว (`detach_files`) แทนการสร้างข้อความสองแบบ transport จึงรับแค่ข้อความที่สร้าง
  แล้วเหมือน provider อื่น
- [x] Load Older: อ่านครั้งแรกได้แค่เมลใหม่สุด (IMAP 200, demo 12) ที่เก่ากว่ามาทีละ batch (IMAP 50) เมื่อ list เลื่อนใกล้ท้าย
  (ล่วงหน้า 25 แถว) หรือ list ว่าง; แถวท้ายแสดง spinner ระหว่างอ่าน, ล้ม → เหตุผล + Try Again (จบการหยุดพักก่อนแบบ Get Mail),
  ลืมความล้มเมื่อเปลี่ยน scope; เมลที่อ่านย้อนไม่ "มาถึง" (ไม่ notify) ไม่ดึง body ล่วงหน้า; ระหว่าง pass อ่านย้อนก่อน scope อื่น,
  ระหว่างพักเป็น pass สั้นของมันเอง — ต่างจากเดิม: Swift หยุดขอเองเมื่อ batch ไม่เพิ่มแถว (ค้าง spinner), ที่นี่ขอต่อจนท้ายเลยจอ
  พอหรือถึงฉบับแรก และแถวท้ายบอกเหตุผลที่ล้มเองแทน notice ("status ใน sidebar บอกเหตุผล")
- [x] Server search: store แสดงผลของตัวเองทันที แล้วถาม server ของทุก account ที่มีที่ให้ค้น (ตาม `in:` แล้ว scope) เมื่อหยุดพิมพ์
  0.8 s (คำยาว ≥ 3 ตัวหรือ filter ล้วน) หรือกด Return / Search on Server; แต่ละ account มี worker และ session ของตัวเอง ส่ง hit
  ทีละ part (IMAP ทีละ mailbox ด้วย `UID SEARCH`, `CHARSET UTF-8` ให้ภาษาไทย) เก็บ header ของ hit ที่ไม่มีไว้ (ค้นครั้งหน้าเจอที่นี่
  แม้ offline; ไม่ notify) ไม่แตะเมลใหม่ที่ sync ยังไม่อ่าน; หน้าละ 25 hit ใหม่ ซ่อนเมลที่เก่ากว่า frontier จนหน้าถัดไปมา (แถวใหม่
  ไม่แทรกกลางที่เห็นแล้ว); แถวท้ายบอกว่ากำลังค้น server ไหน และเหตุผลที่ล้มต่อ account + More Results / Try Again —
  ต่างจากเดิม: หน้าถัดไปมาเองเมื่อเลื่อนใกล้ท้าย (แบบ Load Older) แทนการกด More Results ทุกหน้า ปุ่มเหลือไว้เมื่อบาง server ล้ม;
  ค้นเจอแล้วยังกรองด้วยสิ่งที่ store ตัดสินเองได้ (ยังไม่อ่าน, flag, ไฟล์, วันที่) ผลจึงตรงกับ query แม้ server ตีความต่าง
- [x] Avatars: face ของผู้ส่งเป็น logo ของบริษัทที่เขาเขียนมา (favicon จาก Google ที่รู้แค่ domain, ไม่รับที่เล็กกว่า 32 px)
  ไม่งั้น initials — ใน list, header ของ conversation และกองที่เลือกหลายฉบับ; ถามเฉพาะ domain ของ face ที่อยู่บนจอ, logo ถาม
  ใหม่ทุก 30 วัน (คำตอบแย่ไม่ทับ logo ที่ใช้ได้), domain ที่ไม่มี 7 วัน, ถามไม่ถึง 10 นาที; Settings › General › Reading ›
  Show sender logos ปิดแล้วลืมทั้งหมด, ลบ account ก็ลืม — ต่างจากเดิม: ไม่ใช้ logo ขององค์กรตัวเอง (domain ของ account/alias),
  จำในไฟล์เมลผ่าน disk thread แทน cache folder แยก (ลบ account แล้ว quit ทันทีก็ยังลืม ไม่ต้อง reconcile ตอน launch),
  state ต่อ domain เป็น state machine เดียวใน ore-core ที่ test ได้โดยไม่มีเน็ต; รูปของคน (Gmail People / Microsoft Graph)
  มากับ provider เหล่านั้น (M6h, M6i)
- [x] Notifications เมลใหม่: เมลที่มาถึงหลัง scope อ่านถึงปัจจุบันแล้ว (ไม่ใช่การอ่านครั้งแรก, reset หรือ read-back) ที่รอใน
  Inbox, ยังไม่อ่าน, ไม่ได้มาจากเจ้าของ, ไม่เก่ากว่า 3 วัน — บอกครั้งเดียว (ledger ตาม Message-ID), เกิน 5 ฉบับใน pass เดียว
  เป็น summary ต่อ account; ปุ่ม Mark as Read / Archive / Move to Trash (ทำที่ Ore อยู่, undo ได้) / Reply (ดึง Ore ขึ้นมา),
  คลิกเปิดเมล (summary เปิด Inbox ของ account); เก็บคืนเมื่อเมลถูกจัดการแล้วที่นี่หรือเครื่องอื่น; เงียบขณะหน้าต่าง focus; ขอ
  อนุญาตเมื่อ account แรก sync แล้วเท่านั้น ครั้งเดียวต่อ run; Settings › Notifications: สวิตช์ + ทางไปตั้งค่าของระบบเมื่อระบบปิด
  ของ Ore (Mac/Windows) หรือเหตุผลเมื่อระบบแสดงไม่ได้ — ต่างจากเดิม: ไม่ reconcile กับ notification ที่ค้างจาก launch ก่อน
  (rune-notify ไม่ list สิ่งที่ส่งไปแล้ว)

## M7 — Calendar ✅

- [x] Domain (`crates/ore-calendar`): ปฏิทินและ event (Google Calendar v3 เป็นแม่แบบ: kind, conference, แขก, สิทธิ์แขก,
  reminder), เวลา + zone IANA, RRULE ทุก BY* + RDATE/EXDATE/EXRULE, occurrences + รวมสำเนาข้ามปฏิทิน, layout ของตาราง
  เวลา/แถบหลายวัน/แถวเดือน, เวลาไม่ว่าง + ช่องว่างของทุกคน, reminder ที่ถึงเวลา, สิทธิ์, การแก้แบบ field (+ undo หลังส่ง),
  คำบอกกฎและ preset การซ้ำแบบ Google, iCalendar + คำเชิญในเมล — ต่างจากเดิม:
  - EXRULE ไม่ตัดวันเริ่มของ series เว้นแต่กฎเลือกวันนั้นเอง (ของเดิมตัดเสมอ)
  - VTIMEZONE ที่ระบบไม่รู้จักกลายเป็น zone จริง (DST ทุกปีผ่านกฎ POSIX) แทน offset คงที่ของช่วงเวลาเดียว: เวลาที่อยู่อีก
    ฝั่งของการเลื่อนนาฬิกาก็ถูก
  - เขียน iTIP REPLY ได้ (ของเดิมตอบได้เฉพาะผ่าน Google Calendar API): account IMAP และ Outlook ตอบคำเชิญทางเมลได้ (ต่อสาย
    ใน M7f)
  - บรรทัดที่อ่านไม่ออกในคำเชิญถูกข้าม ไม่ทำให้ทั้งคำเชิญหาย; เวลาแบบ `HHMM` (ไม่มีวินาที) อ่านได้
  - `reverting` ไม่ให้ undo การเลิกซ้ำของ series (instance ที่แก้แยกหายไปแล้ว ใส่กฎคืนก็ไม่กลับมา)
- [x] Store (`CalendarStore`), คำขอถึง service และ intent พร้อม scope และ undo — ต่างจากเดิม:
  - เก็บสำเนาของ service แยกจากคำขอที่กำลังไป และแสดงสำเนา + คำขอทำทับตามลำดับ: ไม่มีตัวนับ pending, recheck และ
    snapshot (ของเดิม sync ต้องข้ามแถวที่ถูกถือแล้วอ่านใหม่ทีหลัง และ Undo ต้องคืน snapshot); สำเนาที่ service ส่งมาระหว่างที่
    การแก้รออยู่ แสดงทันทีโดยการแก้ยังทับอยู่
  - `reached` ("อาจถึง service แล้ว") ไม่ถูกล้างเมื่อ Try Again: create/move/split ที่ลองใหม่ยังค้นก่อนส่งซ้ำ (ของเดิมล้าง
    แล้วอาจได้ "ถูกลบที่อื่น" ผิด ๆ)
  - tombstone ของ instance ที่ไม่มี series แล้วถูกเก็บกวาดตอนจบ listing (ของเดิมสะสมตลอดไป)
  - "This and following" ที่ split ไม่ได้ หรืออ่าน series ไม่ได้ ไม่ขยายไปลบ/แก้ทั้ง series (ของเดิมทำเมื่ออ่าน series พลาด)
  - ทุกการแก้รอ hold เท่ากัน (รวมการตอบคำเชิญ): เปลี่ยนคำตอบเร็ว ๆ ส่งเฉพาะคำตอบสุดท้าย
  - การเปลี่ยนรายชื่อปฏิทินที่ถูกปฏิเสธ ไม่ต้องล้าง token ของรายชื่อ (สำเนาของ service ยังอยู่ครบ)
- [x] Disk (`ore-store` V13: `save_calendars` / `load_calendars` / `clear_calendars`) — ต่างจากเดิม:
  - เก็บเฉพาะสิ่งที่คำนวณใหม่ไม่ได้ (สำเนาของ service, ระยะที่อ่าน, คำขอ) สิ่งที่แสดงคำนวณใหม่ตอนโหลด
  - JSON ของ event และคำขอเขียนด้วยมือทีละ field (ของเดิมใช้ Codable ตามรูปของ type): เปลี่ยนชื่อใน code ไม่ทำให้ไฟล์เก่า
    อ่านไม่ได้, field ที่เพิ่มทีหลังอ่านไฟล์เก่าได้โดยไม่ต้อง migrate
  - อ่านไม่ออก = `Corrupt` ไม่เงียบ (ของเดิม `try?` แล้วได้ค่าว่าง เช่น kind ที่ไม่รับหรือสีหายโดยไม่มีใครรู้)
  - ปฏิทินล้างแล้วอ่านใหม่ได้โดยไม่แตะเมล
- [x] Google Calendar API (`ore_sync::google_calendar`, `CalendarSession`) — ต่างจากเดิม:
  - event ที่อ่านเวลาไม่ออกเป็น `Garbled` (ของเดิมถือว่าถูกลบ: event หายจากที่นี่เงียบ ๆ)
  - Gmail กับ Google Calendar ใช้ client เดียว (`google::Google`): token, การแลก token เมื่อ 401 และคำปฏิเสธเหมือนกัน
  - scope ขอพร้อม Gmail ตอน sign in และแคบเท่าที่ใช้ (`calendar.events`, `calendar.calendarlist`,
    `calendar.settings.readonly`); account ที่ยังไม่อนุญาตปฏิทินหยุดเฉพาะปฏิทินรอ sign in ใหม่ เมลทำงานต่อ, settings ที่ไม่
    อนุญาตแค่ใช้ค่าเดิม; หลัง sign in ใหม่ token เก่าที่ไม่มีสิทธิ์ใหม่ถูกปล่อยแล้วขออีกครั้งทันที (ไม่ต้องรอ token หมดอายุ)
  - ทดสอบกับ Google Calendar ใน memory ทั้งการอ่านและทุกคำขอ (รวม 412 ซ้ำ, คำตอบที่หาย, instance ที่ยังไม่มี id)
- [x] Engine ของ sync ปฏิทิน (`ore_calendar::sync` + `ore_sync::calendar::{Job, run, Syncing}`) — ต่างจากเดิม:
  - เป็น state machine (`step(&mut State, Event, now) -> Effect`) ที่ทดสอบได้โดยไม่มี network หรือนาฬิกาจริง (ของเดิมเป็น
    actor กับ Task, flag และเวลาที่จำไว้ต่อปฏิทิน)
  - นาฬิกาเดียว: full pass ทุก 5 นาทีอ่านสิ่งที่เปลี่ยนของทุกปฏิทินด้วย sync token (คำขอละหนึ่งปฏิทิน) และ `Look` ขณะผู้ใช้ดู
    ปฏิทิน (เมื่อรอบก่อนเก่ากว่า 1 นาที) แทนรอบต่อปฏิทินหลายจังหวะ + jitter ของเดิม; ปฏิทินที่ซ่อนแต่เคยอ่านทันพอ ๆ กับที่แสดง
  - งานละหนึ่งหน้า และคำขอที่ถึงเวลาไปก่อนงานถัดไปของรอบ: การแก้ระหว่างการอ่านครั้งแรกที่ยาวไปถึง service ภายในเวลาของ
    หนึ่งหน้า (ของเดิมส่งเฉพาะต้นและท้ายรอบ การแก้รอจนอ่านปีของทุกปฏิทินจบ)
- [x] ปฏิทินก่อนหนึ่งปีย้อนหลัง อ่านเมื่อผู้ใช้ไปถึง — ต่างจากเดิม:
  - ผ่าน state machine เดียวกับ sync (`LookBack` → job ละหนึ่งหน้า, คำขอที่ถึงเวลายังไปก่อน) แทน Task แยกที่อ่านข้าง ๆ รอบ
  - อ่านแต่ละช่วงเดือนติดกันที่ยังไม่อ่านแยกกัน (ของเดิมอ่านช่วงเดียวจากเดือนแรกถึงเดือนสุดท้ายที่ขาด รวมเดือนที่อ่านแล้วตรงกลาง)
    และไม่ขอช่วงที่ state machine กำลังอ่านซ้ำ; ช่วงที่อ่านไม่ได้ไม่ทำให้ปฏิทินขึ้นว่าอ่านไม่ได้ และถูกขออีกเมื่อผู้ใช้กลับไปดู
  - อ่านช่วงของหน้าข้าง ๆ ไปด้วย (`reading_window`) ก้าวถอยหลังจึงเจอ event ที่อ่านแล้ว
- [x] ดูปฏิทินแล้วอ่านใหม่ (`Look`) เมื่อสลับมาครึ่งปฏิทินหรือหน้าต่างกลับมา focus ขณะแสดง
- [x] Service ของปฏิทินใน memory (`ore_sync::demo::DemoCalendar`) — ต่างจากเดิม:
  - เก็บแถวที่ store คำนวณมากับคำขอ (`Call::rows`) แทนเขียนกฎของแต่ละคำขอซ้ำ (ของเดิมทำ insert/update/move/respond ใหม่
    เองทั้งหมด): demo ทำต่างจาก store ไม่ได้ ตรวจแค่ว่าสิ่งที่คำขอชี้ยังอยู่ (ไม่อยู่ = `Gone` แบบ Google)
  - ลบ series แล้ว instance ที่แก้แยกหายไปด้วย และ token ที่ไม่เคยให้ก็หมดอายุ (ของเดิมรับทุก token)
- [x] Sync ของปฏิทิน: ต่อกับ app (ปฏิทินบน disk ข้างเมล, worker ต่อ account แยกจากเมล, Get Mail / ตื่นจาก sleep, notice ของ `Setback`)
- [x] Sync ของปฏิทิน: scope ของ Google Calendar (account ที่ sign in ก่อนหน้า → ปฏิทินรอ sign in ใหม่, เมลทำงานต่อ)
- [x] Sync ของปฏิทิน: เนื้อหา demo (สัปดาห์รอบวันนี้แบบของเดิม) — ต่างจากเดิม:
  - instance ที่งด (standup ศุกร์ที่ offsite) นอกจากที่เลื่อน, คนเดียวกับเมลตัวอย่าง, วันหยุดวันที่ตายตัวของไทยครบ (สงกรานต์สามวัน)
  - out of office ตรงกับข้อความ ("Away until Thursday" = อังคาร–พุธ), วันเกิดไม่ถูกตัดเป็นวันที่ 28 (ของเดิม `min(day + 2, 28)`),
    ประชุมประจำอยู่เฉพาะวันธรรมดา
- [x] Views: day, week, month, year, schedule, mini month — ต่างจากเดิม:
  - event ของวันหนึ่งเป็น panel ข้าง Month/Year แทน popover: ไม่บังวันที่ดูอยู่ และกด event แล้วเปิดวันนั้นโดยเลือก event ไว้
  - Year เรียบแบบปฏิทินแขวน: หกสัปดาห์ต่อเดือน มีแต่เลข (เสาร์–อาทิตย์จางกว่า วันของเดือนข้าง ๆ จางสุด) ไม่แรเงาตามเวลาที่
    ไม่ว่าง (ของเดิมแรเงาด้วย accent ซึ่งเป็นสีเดียวกับวันนี้) และเลือกจำนวนเดือนต่อแถวตามขนาดหน้า
  - Schedule ก้าวทีละ 28 วันจากวันที่ไป หน้าต่อกันพอดี (ของเดิมหนึ่งเดือนปฏิทิน) และแถวกว้างไม่เกินระยะอ่าน
- [x] Search ของปฏิทิน (ในเครื่อง) — ต่างจากเดิม:
  - ค้นใน memory ด้วย matcher เดียวกับเมล (operator แบบ Gmail ชุดเดียวกัน, ไทยหาได้ทุกที่ในคำ) แทน SQLite FTS แยกของปฏิทิน;
    index fold แต่ละส่วนครั้งแรกที่ถูกค้นแล้วเก็บไว้ระหว่างพิมพ์ (10,000 event: ครั้งแรก ~40 ms, ตัวถัดไป < 10 ms)
  - `from:` = organizer, `to:`/`cc:` = แขก, `filename:` = ไฟล์แนบ (ของเดิมรวมทุกคนเป็นกลุ่มเดียวและไม่สน `filename:`);
    รายละเอียดที่เป็น HTML ค้นเป็นข้อความ ไม่เจอชื่อ tag
  - instance ของ series ที่ถูกแก้แยกอยู่ครั้งเดียว (ของเดิมอาจขึ้นทั้งแถวของมันและครั้งที่ series สร้าง)
  - ที่ผ่านไปเรียงวันล่าสุดก่อน แต่ในวันเรียงตามเวลา; จำกัด 100 อันต่อส่วน (ของเดิม 200 แถวรวม)
  - ผลแทนหน้าปฏิทินในหน้าต่างเดิม เดินหน้า (วันนี้, ก่อน/ถัดไป, view, mini month) จบการค้น
- [x] Search ของปฏิทินบน Google (event เก่ากว่าที่อ่านไว้) — ต่างจากเดิม:
  - การค้นเป็น read ของ state machine ของ sync ต่อ account (ต่อคิวกับ sync, ไม่ถามขณะหยุดพักหรือ signed out, คำใหม่แทนคำที่ยัง
    ไม่ได้ถาม) แทน call แยกที่วิ่งขนานกับ sync; event ที่เจอลง store แบบ read อื่น ๆ จึงอยู่ในผลค้นในเครื่องทันที
  - ส่งเฉพาะสิ่งที่ service เข้าใจจากคำค้นที่แยกแล้ว (`service_searches`): คำที่ต้องมีทุกคำ, กลุ่ม OR ถามทีละทางเลือก, ไม่ส่ง
    `-คำ` / `filename:` / filter (ของเดิมส่งข้อความดิบทั้งก้อนรวม operator); ค้นเฉพาะปฏิทินที่แสดง
  - บอกผลต่อ account: กำลังค้น (ชื่อ account), ค้นแล้ว, หรือเหตุผลที่ล้มตามชนิด (ไปไม่ถึง, ขอถี่ไป, sign in ใหม่, ถูกปฏิเสธ) + Try
    Again (ของเดิมสำเร็จเมื่อมี account ใดตอบ และมีข้อความล้มแบบเดียว); ปุ่มอยู่ท้ายผลเสมอ ไม่ใช่แค่เมื่อไม่เจอ
  - service ใน memory (demo, test) ค้นได้ด้วย ดูได้ใน `--demo` (kickoff เมื่อสองปีก่อน)
- [x] คีย์ เมนู และ Go to Date… ของปฏิทิน — คีย์ชุดเดียวกับเดิม (คีย์เดี่ยวของ Google Calendar + chord ของ Apple Calendar,
  ⌃⌘1 / ⌃⌘2 สลับครึ่ง) และเมนูตามครึ่งที่แสดงแบบ `WindowCommands`; ต่างจากเดิม:
  - Go to Date… เป็นเดือนใน popover ใต้ชื่อหน้าใน toolbar (กดชื่อก็เปิด) วันที่หน้าสร้างรอบรับคีย์บอร์ด เลือกครั้งเดียวก็ไป
    (ลูกศร + Return หรือกด) แทน sheet ที่ต้องเลือกแล้วกด Go; Today อยู่ที่ปุ่มและคีย์ t อยู่แล้ว
  - นอก Mac: หน้าก่อน/ถัดไปเป็น Ctrl+PgUp / Ctrl+PgDn (Ctrl+Alt+ลูกศรเป็นของ desktop) และสลับครึ่งเป็น Alt+1 / Alt+2 (Ctrl+1–5
    คือ view) — ของเดิมมีแต่ Mac
  - Go to Today เปิดเฉพาะเมื่อหน้าไม่ได้อยู่ที่วันนี้หรือกำลังค้น, หน้าก่อน/ถัดไปบอกว่าไปไหน ("Next Week", "Previous Four
    Weeks") ทั้งในเมนูและ tooltip ของลูกศร และเดินได้แม้ยังไม่มีปฏิทิน (ของเดิมปิดจนมีปฏิทิน)
  - Refresh Calendars ถามเฉพาะ service ของปฏิทิน เปิดเมื่อมี account ที่ sync ปฏิทิน; Get Mail ยังถามทั้งเมลและปฏิทิน
  - เมนู Message ของครึ่งปฏิทินมีแค่ Send เพราะ composer ลอยอยู่เหนือทั้งสองครึ่ง (ของเดิมเป็นหน้าต่างของมันเอง); เมนู Event
    มี Open Event, Edit Event, Duplicate Event, Join Video Call, Email Guests…, Accept / Maybe / Decline และ Delete Event;
    เมนู File มี New Event (⌘N) และ Save Event (⌘S) ส่วน New Message ยังอยู่โดยไม่มีคีย์
  - คีย์ที่ปฏิทินมีเป็นของมันเท่านั้นขณะแสดง (⌘+ ที่สุดแล้วไม่ไปขยายตัวอักษรของเมลที่ซ่อนอยู่) และ Escape ปิด list ข้างหน้า
- [x] เลือก event และรายละเอียดของมัน — ส่วนเดียวกับของเดิม (เมื่อไร, ซ้ำ, zone, Join + เบอร์, ที่ + แผนที่, แขก 8 คน + "and N
  more", notes, ไฟล์, ปฏิทิน, การเตือน, Email Guests, Open in Google Calendar); ต่างจากเดิม:
  - popover ไม่มี scrim ห้อยจาก chip ที่กด (ข้าง block ในสัปดาห์และเส้นในเดือน ใต้แถบ แถวของ Schedule และบรรทัดชื่อของ block
    ใน Day) กลับด้านเมื่อไม่พอ: กด event อื่นเปิดของอันนั้นทันที กดที่ว่างปล่อย (ของเดิมต้องปิดก่อน)
  - การเลือกกับรายละเอียดเป็น enum เดียว (`Picked`) และ Escape ถอยทีละขั้น: ปิดรายละเอียด แล้วปล่อย event; e / ⌘O เปิดอีกครั้ง
  - ลิงก์ในรายละเอียด (notes, ที่, ไฟล์, Join) ผ่านการตรวจลิงก์ชุดเดียวกับเมล ลิงก์ที่ข้อความเขียนเป็นที่อื่นถามก่อนเปิด
    (ของเดิมเปิดทันที); mailto เปิด composer ของ Ore
  - ปฏิทินที่เห็นแค่ว่าง/ไม่ว่าง: block ไม่เขียนที่ และรายละเอียดมีแค่เวลา ปฏิทิน และการเตือน (กฎเดียวที่ `Look`)
  - zone ของ event บอกเฉพาะเมื่อ offset ต่างจากของผู้ใช้ (Jakarta ไม่ขึ้นสำหรับคนที่อยู่กรุงเทพ)
- [x] ตอบคำเชิญ ลบ และ undo — Going? (Yes / Maybe / No) ท้ายรายละเอียด, ปุ่มลบ, เมนูของ event (คลิกขวา) และเมนู Event ใน
  menu bar; ถาม scope ของ series และว่าจะบอกแขกไหมเหมือนเดิม; notice + Undo และ ⌘Z ด้วยข้อความเดิม; ต่างจากเดิม:
  - คำถามเป็น state machine เดียว (`asking`) ที่ทุกทางเข้า (รายละเอียด, คีย์, เมนู) ใช้ร่วม และสิ่งที่ทำได้ตัดสินที่เดียว
    (`Actions` จาก `Permissions`): ปุ่ม คีย์ และเมนูจึงเปิด/ปิดตรงกันเสมอ
  - ลบด้วย Backspace, Delete หรือ ⌘⌫ ได้ทั้งหมด; Join Video Call มีคีย์ ⇧⌘J
  - การเปลี่ยนปฏิทินอยู่ใน History เดียวกับเมล: ⌘Z เอาคืนอันใหม่สุดไม่ว่าจะเป็นเมลหรือปฏิทิน และเอา account ออกลืมการเปลี่ยน
    ของมันทั้งสองแบบ; store ไม่ส่งการเอาคืนถึงปฏิทินที่ไปพร้อม account แล้ว
  - instance ที่ series ไม่ได้สร้าง (เลยจุดจบหลัง split, วันที่ series ไม่ลง) ไม่ถูกแสดงหรือแก้เหมือนมีอยู่
- [x] Event editor — panel ข้างหน้า มีส่วนเดียวกับของเดิม (ชนิด, ชื่อ, When, Calendar + สี, Details + Google Meet, Guests,
  Notifications, ว่าง/ไม่ว่างและใครเห็น, ของ out of office / focus time / working location) เปิดจากปุ่ม + ใน toolbar, c / ⌘N,
  Edit / Duplicate ในรายละเอียด เมนูของ event และเมนู Event; ต่างจากเดิม:
  - กฎทั้งหมดอยู่ใน `Draft` ของ domain (ของเดิมอยู่ใน view): เลื่อนเริ่มแล้วจบตาม, การซ้ำรายสัปดาห์ย้ายวันตาม, แขกคนแรกพา
    ผู้ใช้เข้ารายชื่อ, ชนิดตั้งสิ่งที่มันต้องการ — test ได้โดยไม่มี UI
  - เปิด/ปิดเป็น state machine เดียว (`Editing`): เปิด event อื่นหรือปิดขณะมีการแก้ถามก่อน ไม่ว่าจะมาจากทางไหน
  - ⌘S บันทึก (ของเดิมไม่มีคีย์) Return ในชื่อก็บันทึก; Escape ปิด; ปิดแล้วคีย์ของปฏิทินใช้ได้ทันที (⌘Z เอาการเพิ่มคืน)
  - ระหว่าง editor เปิด คีย์ที่จะเปลี่ยน event ที่เลือกไว้ข้างหลัง (⌫, e, คำตอบ) รอ — ของเดิม ⌫ ลบ event ข้างหลังได้
  - ที่อยู่แขกที่พิมพ์ค้างไว้เข้าตอนบันทึก ที่อยู่ผิดบอกใต้ช่องและหยุดการบันทึก
  - วันหยุดที่อ่านอย่างเดียว Duplicate ได้ (สำเนาไปอยู่บนปฏิทินของผู้ใช้)
- [x] Editor: การซ้ำแบบกำหนดเอง (Custom… sheet) — ทุก n วัน/สัปดาห์/เดือน/ปี, วันในสัปดาห์, รายเดือนตามวันที่หรือวันในสัปดาห์,
  จบไม่มี/วันที่/จำนวนครั้ง; ต่างจากเดิม:
  - กฎอยู่ใน `CustomRepeat` ของ domain (ของเดิมเป็น `@State` ใน sheet) — test ได้โดยไม่มี UI; sheet บอกการซ้ำเป็นคำระหว่างสร้าง
    (ของเดิมไม่บอกจนกด Done)
  - เลือกแบบเดิมอีกครั้งไม่นับเป็นการแก้ (ไม่ถาม Discard, Save ไม่ส่งอะไร) และวันที่ series เว้นไว้คงอยู่
  - เลื่อนวันแรกแล้ว รายเดือนตามวันที่หรือวันในสัปดาห์ของผู้ใช้ย้ายตามด้วย (ของเดิมย้ายแค่รายสัปดาห์วันเดียว)
  - วันในสัปดาห์เรียงจากวันแรกของสัปดาห์ที่ผู้ใช้ตั้ง (ของเดิมเริ่มวันอาทิตย์เสมอ)
- [x] Editor: คำแนะนำแขกจากรายชื่อ — พิมพ์ในช่อง Guests ตั้งแต่ 2 ตัวอักษร คนที่เคยพบบน event และในเมลขึ้นใต้ช่อง 8 คน
  (พบบน event ก่อน แล้วที่พบบ่อยกว่า) ไม่มีผู้ใช้เองและคนที่อยู่ในรายชื่อแล้ว; ต่างจากเดิม:
  - เลือกแล้วเชิญทันทีด้วยชื่อที่ถูกเรียกบ่อยสุด (`ชื่อ <address>`) ที่พิมพ์ไว้ก่อนหน้าในช่องคงอยู่ (ของเดิมใส่ที่อยู่ลงช่อง
    แล้วรอ Return หรือการบันทึก และชื่อมาได้เฉพาะเมื่อคนนั้นยังอยู่ในรายการตอนนั้น)
  - ทุกคำที่พิมพ์ต้องเป็นต้นคำของชื่อหรือ address ไม่สนเครื่องหมายเสียงและตัวพิมพ์ ภาษาไทยได้ domain เป็นคำหนึ่ง
    ("anan w", "ore" หาเจอ — ของเดิมเทียบทั้งข้อความกับต้นคำเดียว)
  - ↓/↑ วนในรายการ แถวแรกเลือกไว้ Return เชิญ Escape ปิดรายการโดย editor ยังอยู่ Tab ปิดแล้วไปช่องถัดไป กดที่อื่นได้เลย
  - คนในเมลมาจาก From/To/Cc ของ 2,000 ฉบับล่าสุด ไม่นับ Junk และไม่เคยนับ Bcc; event ที่ถูกยกเลิกและห้องไม่นับ
  - หาในหน่วยความจำทุกตัวอักษร (ไม่ต้องรอให้หยุดพิมพ์แบบของเดิม) — กฎทั้งหมดอยู่ใน domain test ได้โดยไม่มี UI
- [x] ลากเพื่อย้าย ยืด และสร้าง event, ⌥ + ลูกศร — ลากใน Day/Week (ข้ามวันและลงชั่วโมงทีละ 15 นาที), แถบทั้งวัน (ข้ามวัน) และ
  Month (ข้ามวันและสัปดาห์), ยืด/หดที่ขอบล่าง, ⌥↑/⌥↓ 15 นาที ⌥←/⌥→ หนึ่งวัน (อยู่ในเมนู Event ด้วย); ถาม scope และแขกเหมือน
  การแก้; ต่างจากเดิม:
  - ลากบนชั่วโมงที่ว่างวาด event ใหม่ที่เปิดใน editor และดับเบิลคลิกวาง event ยาวตามค่า default ที่ 15 นาทีนั้น (ของเดิมไม่มี)
  - ระหว่างลาก ตัวเดิมจางอยู่ที่เดิม และ ghost ที่ลอยขึ้นบอกว่าปล่อยแล้วจะไปอยู่ไหนพร้อมเวลาใหม่: ยืด/หดอยู่ในช่องของมันเอง
    ย้ายเต็มวันที่จะไป, ในเดือนอยู่แถวแรกที่ว่างจึงไม่บัง event อื่น; Escape วางคืน
  - การกดกลายเป็นการลากเมื่อไปครึ่ง 15 นาทีหรือครึ่งวัน กดเฉย ๆ (รวมที่ขอบล่าง) ยังเปิดรายละเอียด; การลากเป็น state machine
    เดียว (`dragging`) ที่ทุก view ใช้ร่วม และยกขึ้นแล้วปิดรายละเอียดกับเมนูของ event
  - ทุกการย้ายอ่านบนนาฬิกาของ zone ที่ปฏิทินแสดง (`ore_calendar::moving`): วางที่เส้น 10:00 ก็เริ่ม 10:00 แม้วันนั้นเลื่อน
    นาฬิกา, ยืดไม่สั้นกว่า 15 นาทีและไม่เลยวันที่มันจบ, ย้ายในเดือนคงเวลาของวัน — test ได้โดยไม่มี UI
  - ยืดได้ที่ขอบล่างเฉพาะในวันที่ event จบ (event ข้ามเที่ยงคืนไม่มีขอบกลางทาง); ระหว่าง editor เปิดไม่มีอะไรถูกลากหรือย้ายด้วยคีย์
  - ⌥ + ลูกศรอยู่ในเมนู Event และ Settings (ของเดิมมีแค่ในคีย์และ VoiceOver) และช่องที่กำลังพิมพ์เก็บไว้เลื่อน caret
  - screen reader (VoiceOver บน Mac, AT-SPI บน Linux) เสนอบน event เหมือนเดิม: Edit, Move 15 Minutes Earlier/Later (ไม่ใช่
    event ทั้งวัน), Move to the Day Before/After และ Delete เท่าที่ผู้ใช้ทำได้ (`chips/spoken`, `El::a11y_action`) — เลือก event
    ก่อนแล้วไปทางเดียวกับเมนู Event และ ⌥ + ลูกศร รวมคำถาม series/แจ้งแขก; ที่อ่านได้อย่างเดียวไม่เสนออะไรนอกจากเปิด
- [x] แจ้งเตือนก่อน event — reminder แบบ pop-up ของปฏิทินที่แสดง ใน notifications ของระบบ พร้อม Join (มี video call) และ
  Snooze 5 Minutes, กดแล้วเปิด event พร้อมรายละเอียด; สวิตช์ Alert before events ใน Settings › General › Notifications; ต่างจากเดิม:
  - บอกตอนนาฬิกาถึงขณะ Ore เปิดอยู่ แทนการตั้งล่วงหน้า 64 อันกับระบบ (rune-notify post ได้อย่างเดียว) — ไม่ติดเพดาน
    และ event ที่ถูกย้ายตอน Ore ปิดก็ไม่เตือนที่เวลาเก่า แต่ reminder ที่ถึงตอน Ore ปิดไม่ถูกบอกทีหลัง
  - ข้อความ "In 10 minutes" คิดตอนที่แสดง: look ที่มาช้า (เครื่องหลับ) บอก event ละครั้งเดียว ไม่บอก event ที่จบแล้ว
  - สวิตช์อยู่กับ Notify about new mail ใน Settings › General › Notifications (ของเดิมอยู่ใน Settings › Calendar) แถวเตือน
    เมื่อระบบปิด notifications ของ Ore จึงอยู่ที่เดียว
- [x] Find a Time — ปุ่มท้ายส่วน Guests ของ editor เปิด sheet ที่วางวันของแขกเทียบกัน พร้อมเวลาแรก ๆ ที่ทุกคนว่าง กดแล้ว event
  ย้ายไปที่นั่น; ต่างจากเดิม:
  - แถว You มาจากปฏิทินในเครื่อง (ปฏิทินหลักของทุก account ทั้งที่แสดงและซ่อน) ไม่ได้ถาม service: เห็นทันทีแม้ offline และนับ
    account อื่นของผู้ใช้ด้วย (ของเดิมถามเวลาของปฏิทินที่ event อยู่ ซึ่งอาจไม่ใช่ของผู้ใช้)
  - event ที่แก้อยู่ไม่นับในแถว You ตามตัวมันเอง (id หรือ UID + ตำแหน่งใน series) แทนการลบทุกอย่างในเวลาที่บันทึก: ประชุมอื่นที่
    ทับเวลาเดียวกันยังเห็น
  - ถามเป็น job ของ worker ปฏิทินของ account (ต่อจาก job ที่ทำอยู่ แทนคำถามของวันก่อนที่ยังไม่ได้ถาม); worker ที่หยุด account
    ที่หยุดพัก signed out หรือไม่ได้ sync ตอบ sheet เสมอ ไม่ค้าง loader
  - Google: scope แคบ `calendar.events.freebusy` และถามทีละ 50 คนตามที่ Google รับ; account ที่ sign in ก่อนมี scope เห็นเหตุผลใน
    sheet ("sign in again, and allow it.") โดยปฏิทินทำงานต่อ
  - แถบของแต่ละคนมีคำบอก assistive technology ("busy 09:00 – 10:00", "not shared", …) และช่องที่ event อยู่เป็นปุ่ม pressed
- [x] Calendar Settings — เมนูของแถวปฏิทินเปิด sheet ที่ตั้งชื่อ สี (palette ของ Google) และ notification ของปฏิทิน และเอา
  ปฏิทินของคนอื่นออกจากรายชื่อ (ถามก่อน); ต่างจากเดิม:
  - เอาออกทันทีแบบ local-first พร้อม Undo ใน notice ระหว่าง 5 วินาทีแรก ทำได้แม้ offline (ของเดิมรอคำตอบของ Google ใน sheet
    และแสดง error ใน sheet); Google ปฏิเสธ = ปฏิทินกลับมาพร้อมบอกเหตุผล
  - notification ตั้งได้ทุกปฏิทินที่อ่านได้ (ของเดิมเฉพาะที่เขียนได้) เพราะเป็นค่าของผู้ใช้ในรายชื่อเอง; ปฏิทินที่เห็นแค่เวลาว่างไม่มี
  - Add Notification ให้เวลาที่ยังไม่มีอันไหนใช้ (10 นาที, 15, 30, …) แทน 10 นาทีซ้ำ — event editor ได้กฎเดียวกัน
  - สีของปฏิทินที่ palette ไม่มี (ตั้งจากที่อื่น) แสดงนำหน้าพร้อมวง ไม่ใช่ไม่มีสีไหนถูกเลือก และอยู่ให้กลับไปเลือกได้หลังเลือกสีอื่น
- [x] Add Calendar — ปุ่มท้าย sidebar ของปฏิทินเปิด sheet ที่เพิ่มปฏิทินที่คนอื่นแชร์ให้ด้วย ID (email หรือ Calendar ID); ต่างจากเดิม:
  - รอคำตอบของ service ใน sheet ("Adding…") เพราะมีแต่ service ที่รู้ว่ามีปฏิทินนั้นและ account เห็นได้; เหตุผลที่ไม่ได้อยู่ใน sheet
    ลองใหม่ได้ทันที; Cancel เลิกรอแต่ไม่เลิกขอ: ปฏิทินที่ service เพิ่มให้ภายหลังก็เข้ารายชื่อ
  - ทำเป็น job ของ worker ปฏิทินของ account (ต่อจาก job ที่ทำอยู่ หรือรอบของตัวเอง) แล้วอ่าน event ของปฏิทินนั้นต่อทันที แทน
    sync ใหม่ทั้งรอบ; worker ที่หยุด, account ที่ signed out หรือถูกเอาออก ตอบ sheet เสมอ ไม่ค้าง
  - ปฏิทินที่อยู่ในรายชื่อแล้ว (ซ่อนไว้) ถูกแสดงอีกครั้งแทน error; เพิ่มกลับปฏิทินที่เพิ่งเอาออก (ยังรอส่ง) = ยกเลิกการเอาออก
  - เพิ่มลงแบบแสดง event ทันที (ของเดิมส่งแค่ id ซึ่ง Google เพิ่มโดยไม่แสดง event)
  - sheet ปิดเองเมื่อ account ของมันหาย (และ Calendar Settings เมื่อปฏิทินหรือ account ของมันหาย) แทนที่จะค้างเปิด
- [x] เลือก event ด้วยคีย์บอร์ด — ← / → เดินหน้า, ↓ หรือ Tab เลือก event ถัดไป ↑ หรือ ⇧Tab ก่อนหน้า (วันต่อวัน ทั้งวันก่อน
  แล้วตามเวลาเริ่มและชื่อ, เฉพาะที่หน้าวาดให้เห็น), Return เปิดรายละเอียด; เลยปลาย Tab เดินต่อไปที่ control ของหน้าต่าง; ต่างจากเดิม:
  - ↑/↓ เลือกได้ตั้งแต่ยังไม่มี event ที่เลือก (ของเดิมเว้นไว้ให้ลูกศรเลื่อนตาราง ซึ่ง rune ไม่ทำเมื่อไม่มีอะไร focus)
  - เลื่อน event ที่เลือกเข้ามาให้เห็น และรายละเอียดที่เปิดอยู่ตามไปที่ event ใหม่ เหมือนกด event อื่น
  - Next / Previous Event อยู่ใน Settings › Shortcuts; ช่องที่กำลังพิมพ์เก็บคีย์ที่ไม่ได้กด ⌘ ⌃ หรือ ⌥ ไว้ทั้งหมด
- [x] Invitation card ในเมล — การ์ดเหนือเนื้อหาของเมลที่มีไฟล์ปฏิทิน: อะไร เมื่อไร (และการซ้ำ) ที่ไหน ใครจัด ทับกับอะไร แล้ว
  Going? Yes / Maybe / No ที่ตอบบนปฏิทิน; ต่างจากเดิม:
  - หาสำเนาและนับการทับเฉพาะบนปฏิทินของผู้ใช้เอง (primary) ไม่ใช่ทุกปฏิทินที่แสดง: ปฏิทินของเพื่อนร่วมงานที่แชร์มาจึงไม่ถูกตอบแทน
    หรือนับเป็นการทับ; เลือกสำเนาของ account ที่เมลมาถึงก่อน
  - ตรงกับปฏิทินใหม่ทุกครั้งที่ปฏิทินเปลี่ยน แทนสั่ง refresh แล้วรอ 5 วินาทีดูอีกครั้ง: คำเชิญที่ปฏิทินยังไม่มีขอให้ account อ่าน
    ปฏิทินทันทีครั้งเดียว (account ที่หยุดพักรอให้ครบ) และการ์ดตามมาเมื่อสำเนามาถึงไม่ว่าเมื่อไร
  - ตอบผ่าน intent ของ store แบบ local-first (ทำได้แม้ offline; เปลี่ยนใจก็กดคำตอบอื่น) แทนรอ service; series ตอบทั้ง series,
    instance ตอบ instance
  - บอกการซ้ำเป็นประโยคเดียวกับรายละเอียดของปฏิทิน ("Weekly on Tuesday, 4 times") แทน "Repeats"; การทับเกินสามชื่อบอกจำนวน
    ที่เหลือ ("and 3 more") แทนตัดทิ้งเงียบ ๆ; COUNTER บอกว่าแขกเสนอเวลาอื่น
  - อ่านไฟล์บน disk thread และ worker ไม่ใช่บน main; ไฟล์ที่ไม่ใช่ UTF-8 อ่านเป็น Latin-1 เหมือนเดิม
  - ยังไม่ส่งคำตอบทางเมล (iTIP REPLY มีใน domain แล้ว) ให้ account ที่ไม่มีปฏิทินใน Ore: การ์ดของ account นั้นบอก "Not on your
    calendar yet"

## M8 — สิ่งที่ยังขาดเมื่อเทียบกับ release notes ของเดิม ✅

ไล่ release notes ทุกฉบับของ Ore เดิมเทียบกับโค้ด แล้วทำส่วนที่ยังไม่มี

- [x] ดึงแถวข้าง ๆ ฉบับที่เปิดล่วงหน้า ("the messages next to the one you are reading load ahead of opening them") — ข้างละ 2
  แถว ใกล้ก่อน (+1, −1, +2, −2) เหมือนเดิม; ต่างจากเดิม:
  - ถาม disk ครั้งเดียวทุกครั้งที่ฉบับที่เปิดเปลี่ยน แล้วเข้าคิวเดียวกับเมลใหม่ที่ดึงล่วงหน้า (หลังฉบับที่ reader หรือ composer รอ)
    แทน task แยกต่อฉบับ; เกณฑ์ขนาดไฟล์ใช้กับทุก provider (ทุก provider ของ Ore ดาวน์โหลดทั้งฉบับ ไม่ใช่แค่ Graph)
- [x] ลบ account พร้อมเลิกให้สิทธิ์ Ore ("Remove and Revoke Access" ของ Google, "Remove and Open App Permissions" ของ Microsoft)
  — dialog ของ Remove… มีปุ่มตามที่ provider ทำได้ เหมือนเดิม: Gmail ขอ Google เลิกให้สิทธิ์ (RFC 7009), Outlook เปิดหน้า
  app permissions ของ account (ส่วนตัวหรือของที่ทำงาน) ให้ผู้ใช้เอา Ore ออกเอง, iCloud/IMAP ลบอย่างเดียว; ต่างจากเดิม:
  - การขอเลิกให้สิทธิ์ทำบน worker ของ keychain ตามลำดับเดียวกับการลืม secret (อ่าน → ลืม → ขอ service) แทน task ลอย ๆ:
    ลบ account ทันที, เลิกไม่ได้หรือไม่มี secret → notice บอกให้เอา Ore ออกจาก security settings ของ account เอง
  - Outlook ส่วนตัวกับของที่ทำงานแยกด้วย `tid` ใน ID token ตอน sign in เหมือนเดิม แต่เป็นชนิดของ provider
    (`Provider::Microsoft(Directory)`, tag `microsoft-personal` บน disk) แทน tenant id ที่ถือไว้กับ account; account ที่ Ore
    ก่อนนี้เพิ่มอ่านเป็นของที่ทำงาน
  - ข้อความพูดถึง "your other computers" แทน "your other Macs" เพราะ Ore รันได้หลายระบบ
- [x] เปิด conversation แล้วโหลดเมลที่เหลือของ thread จาก server ("opening a conversation loads the rest of its thread") —
  ถาม server ของ account ครั้งเดียวต่อ conversation ตลอดที่ Ore เปิด เฉพาะเมื่อ server ยังมีเมลเก่ากว่าที่ sync อ่านนอก Trash/Junk;
  Gmail ถามด้วย `threadId`, Outlook ด้วย `conversationId`, IMAP ด้วย Message-ID ของฉบับแรกกับสามฉบับท้ายใน header ทั้งสามตัว
  ทีละ mailbox (ไม่เกิน 50 ฉบับต่อ mailbox) เหมือนเดิม; ล้ม → ถามใหม่เมื่อเปิดครั้งหน้า; ต่างจากเดิม:
  - ทำบน worker ค้นของ account (ร่วมกับหน้าของการค้นบน server) ไม่ใช่ connection ของ sync: เปิด conversation ไม่ต้องรอ pass ที่
    กำลังอ่าน และ pass ก็ไม่ต้องรอมัน; change set ของคำตอบเข้า store บน UI thread ตามลำดับเดียวกับของ sync จึงไม่ต้องตรวจซ้ำ
    ว่าชนกับ pass (`recheck` ของเดิม)
  - เมลที่ sync ยังไม่อ่าน (เมลใหม่บน server) ปล่อยให้ sync นำมาเอง แทนเก็บเป็นเมลใหม่จากคำตอบ: แจ้งเตือนและการดึงล่วงหน้าจึง
    มาจากที่เดียว
  - ล้มแล้วเงียบ (ไม่มีใครรอ: reader แสดงสิ่งที่ Ore มี) ไม่บอก sync; account ที่รอ sign in ใหม่ไม่ถูกถาม (ไม่ส่งรหัสที่ server
    ปฏิเสธซ้ำ)
  - Outlook เชื่อ `conversationId` ไม่กรองด้วย Message-ID อีกชั้นแบบเดิม: store ของ Ore รวมเมลที่ id ของ conversation ตรงกัน
    อยู่แล้ว (sync อ่านถึงเมื่อไรก็รวม) การกรองจึงแค่เลื่อนเมลพวกนั้นออกไป; IMAP ยังกรอง (`related`) เหมือนเดิม เพราะ SEARCH
    HEADER เจอเมลที่แค่มี id อยู่ใน text ได้
  - ไม่นำเมลใน Spam/Junk และ Trash มา (เดิม Gmail นำมาทั้ง thread): ดูที่เดียวกับการค้น All Mail ทุก provider
  - แก้ไประหว่างทาง: list ที่เห็นท้ายตอนมีไม่กี่แถวเคยขอเมลเก่าต่อเมื่อ pass แรกเติมแถวเข้ามา แม้ท้ายจะไกลออกไปแล้ว — ตอนนี้วัด
    ระยะถึงท้ายกับแถวที่มีตอนนี้
- [x] หน้าต่างอยู่บนจอและ list คงความกว้างที่ลากไว้ ("The window stays on the screen. One left wider than the screen fits it
  again the next time Ore opens", "The list beside a message keeps the width you drag it to") — เปิดครั้งหน้าที่เดิม ขนาดเดิม
  และ maximize/เต็มจอเหมือนเดิม; กรอบที่ใหญ่กว่าหรือล้นจอที่มันอยู่ถูกจัดให้พอดี; ต่างจากเดิม:
  - เก็บส่วนของ list (ratio ของ split) ไม่ใช่ความกว้างเป็น point: ขยายหน้าต่างแล้ว list กับ reader โตตามกัน
  - เก็บความกว้างของ sidebar และว่าซ่อนอยู่ไหมด้วย
  - เก็บตอนปิดครั้งเดียว ไม่ใช่ทุกครั้งที่ลาก
- [x] วันที่ใน list บอกวันในสัปดาห์แบบสั้น ("dates in the list show a short weekday") — วันนี้เป็นเวลา, เมื่อวานเป็น
  "Yesterday", 2–6 วันก่อนเป็นวันในสัปดาห์ นับเป็นวันบนปฏิทิน และเลื่อนตามเมื่อวันเปลี่ยน (เที่ยงคืน, ตั้งนาฬิกา, ย้าย zone)
  เหมือนเดิม; ต่างจากเดิม: ก่อนนั้นยังเป็น "3 Dec" / "3 Dec 2025" แบบที่ reader และส่วนอื่นของ Ore ใช้ แทนวันที่แบบตัวเลข
- [x] ล้อเมาส์เหนือเมลเลื่อนทั้ง conversation ("the mouse wheel scrolls the whole thread while the pointer is over a
  message") — ใน Rune เป็นอยู่แล้ว: conversation เป็นหน้าเลื่อนแนวตั้งหน้าเดียว และบรรทัด preformatted ที่ยาวเกินหน้า
  (`scroll_x`) รับแค่การเลื่อนแนวนอน การเลื่อนขึ้นลงจึงถึงหน้าเสมอ; มี test ยึดไว้
  (`the_wheel_over_a_message_scrolls_the_whole_conversation`)
- [x] list เปลี่ยน mailbox หรือการค้น crossfade และแถวเลื่อนเมื่อออกหรือสลับที่ ("Switching mailbox or search crossfades the
  list. Rows glide when they arrive, leave, or change order") — mailbox/การค้นแต่ละอันเลื่อนในที่ของมันเอง (`message-scroll-…`)
  จึง crossfade, แถวที่ออกจางที่เดิมแล้วแถวล่างเลื่อนขึ้น, แถวที่สลับที่เลื่อนไปที่ใหม่ ทั้งที่ผู้ใช้ทำเองและที่มาจาก server
  หรือ disk (`Shown::moves_to` ตามกฎของ `RowsChange` เดิม: Replace/Rearrange ขยับ, Refine/Refresh ไม่); ต่างจากเดิม:
  - แถวที่มาใหม่ (เมลใหม่, เมลเก่าที่โหลด, undo) ลงที่ของมันทันที ไม่เลื่อนเข้า: Rune ถือแถวของ list ที่คนกำลังอ่านไว้นิ่ง
    (growth แบบ live มีแค่ท้ายที่ปักไว้ ซึ่ง list ที่ใหม่สุดอยู่บนไม่ใช่)
  - แถวที่ออกจางที่เดิมเสมอ แต่ถ้ามีสิ่งที่ไม่มีใครก่อลงมาก่อนที่ว่างของมันปิดเสร็จ (body ของข้อความถัดไปจาก disk, ข่าวจาก
    server) Rune ปิดที่ว่างทันทีและแถวล่างขยับขึ้นทีเดียว — growth stack ทิ้งแถวที่กำลังปิดใน commit แบบ `cut` ทั้งที่
    `Tx::instant` บอกว่าการเคลื่อนไหวที่ commit ก่อนเริ่มไว้ยังวิ่งต่อ; ยังเป็นแบบนี้ใน `dev` ล่าสุด (e821b30) จึงรอแก้ที่ Rune
    แทนการขอ `Tx::animated` ให้ทุกอย่างใน commit นั้น (ซึ่งจะทำให้ของที่มาเองขยับไปด้วย)
  - แก้ไประหว่างทาง: test ของ app เคยสร้างหน้าต่างด้วย `Runtime::new` ที่ให้ทุกการเปลี่ยนขยับ ต่างจากหน้าต่างจริงที่สิ่งที่
    ไม่มีใครก่อลงทันที — ตอนนี้สร้างจาก `spec()` เดียวกับ app
- [x] Increase Contrast ให้ event คงความเข้มและมีเส้นรอบ ("Increase Contrast keeps them at full strength and outlined") —
  event ที่จบแล้วหรือปฏิเสธไม่จางทุกที่ที่แสดง และทุก block ใน grid กับแถบ (ทั้งวัน/หลายวัน) มีเส้นสีของมันรอบ 1 pt (ที่เลือก
  อยู่ 2 pt) เหมือนเดิม; ต่างจากเดิม:
  - ทั้งหน้าต่างตามด้วย: scheme ของ contrast ที่เพิ่มดึงคำ/ไอคอนที่จางเข้าหาหมึกและเส้นขอบเข้มขึ้น (`Kit::increased_contrast`)
    แทนที่ SwiftUI ทำให้สีระบบเอง — สร้างครั้งเดียวตอน launch ไม่ใช่ทุก frame
  - ใช้ได้ทุกระบบที่ Rune อ่านค่านี้ (Increase Contrast ของ Mac, contrast theme ของ Windows, `contrast` ของ Linux)
- [x] reader เลื่อนตามทิศใน list ("Moving to a message further down the list slides the reader up from below; one
  further up slides down from above. The action bar stays put. Reduce Motion only fades") — เมลที่ต่ำกว่าเมลก่อนใน list
  ขึ้นมาจากข้างล่างหนึ่งก้าว (32 pt) พร้อมจางเข้า, ที่สูงกว่าลงมาจากข้างบน, ปุ่มบน toolbar อยู่นิ่ง, Reduce Motion แค่จาง
  เหมือนเดิม (`reader::Arrival`, `ore_ui::motion`); ต่างจากเดิม:
  - เมลที่เปิดแทนเมลที่ถูกย้ายออก (archive แล้วเมลถัดไปเปิด) แสดงที่ของมันทันที เหมือนเดิมที่หาเมลก่อนใน list ไม่เจอ — และ
    undo ที่เอาเมลนั้นกลับมาลงมาจากข้างบน เพราะมันอยู่เหนือเมลที่แสดง
  - หน้าที่ถูกแทนหายทันที ไม่จางทับหน้าใหม่ (เดิม SwiftUI สลับเนื้อหาในที่เดิม) และกลับจากปฏิทินมาที่เมล หน้าไม่ขึ้นมาซ้ำ
    (`Reader::rest`)
  - ปฏิทินเดิมเลื่อนช่วงเวลาไปข้าง ๆ ด้วย modifier เดียวกัน (`slideIn(from: HorizontalEdge)`) ซึ่งไม่อยู่ใน release notes;
    `ore_ui::motion` รองรับทิศซ้าย/ขวาไว้แล้ว แต่หน้าของปฏิทินยังไม่ได้ key ตามช่วง จึงยังไม่ทำ
- [x] สีอ่อนตามขอบบนของหน้าต่าง ("A soft color wash runs along the top of the window") — พีชทางซ้ายถึงลาเวนเดอร์ทางขวา
  (มืด: ถ่านแดงถึงพลัม) โปร่ง 55 % / 45 % จางลงจนหมดที่ 160 pt, เรียบภายใต้ Reduce Transparency และ Increase Contrast เหมือนเดิม
  (`ore_ui::wash`); ต่างจากเดิม: อยู่บนผิวที่ toolbar, list, reader และหน้าของปฏิทินวางอยู่ (แผ่นหลักของหน้าต่าง) ไม่ใช่ใต้
  sidebar — ใน Ore นี้ sidebar วางบนกรอบของหน้าต่าง ไม่ใช่กระจกลอยเหนือผิวเดียวกันแบบ macOS 26, wash จึงอุ่นหัวของสิ่งที่อ่าน
  ตามที่เดิมตั้งใจ ("warms the headers") และ sidebar เรียบ
- [x] แถวที่เลื่อนใต้ switch Mail | Calendar และใต้แถบล่างของ sidebar จางหาย ("Rows that scroll under it still fade out",
  "Rows that scroll under the sidebar footer blur … in both Mail and Calendar") — list ของ sidebar ทั้งเมลและปฏิทินเป็น
  rune-kit `Sidebar` ซึ่งจางขอบบนและล่าง 16 pt เฉพาะเมื่อมีแถวซ่อนอยู่ตรงนั้น (`scroll_edge_fade`) อยู่แล้ว; ไม่มีเส้นใต้ switch;
  ต่างจากเดิม: แถวไม่ลอดใต้ปุ่ม Add Account / Settings แล้วเบลอ แต่จางลงก่อนถึงแถบล่าง (แถบไม่ทับแถว จึงไม่มีอะไรให้เบลอหลังไอคอน)
  และ switch อยู่บน toolbar ของแผ่นหลัก ไม่ได้อยู่เหนือ sidebar — ขอบบนของ list ใน sidebar จางแบบเดียวกัน
- [x] switch Mail | Calendar ที่เดิมไม่ว่า sidebar เปิดหรือปิด ("Mail and Calendar switch with envelope and calendar icons in
  the title bar, in the same place whether the sidebar is open or closed") — ไอคอนซองจดหมายกับปฏิทินมีอยู่แล้ว และปุ่มซ่อน/แสดง
  sidebar อยู่ถัดไฟจราจรที่เดิมทั้งสองแบบ ปุ่มจึงอยู่ใต้ pointer ให้กดกลับได้ทันที (เดิมปุ่มไปอยู่ท้ายหัวของ sidebar ตอนเปิด);
  ต่างจากเดิม: switch ยังนำหน้า toolbar ของแผ่นหลัก — ถัดปุ่มเมื่อ sidebar ปิด, ขอบซ้ายของแผ่นเมื่อเปิด — เพราะ rune-kit ไม่มีที่
  ให้วางของถัดปุ่มบนแถบหัวของ sidebar และไม่บอก app ว่า sidebar ที่ peek อยู่ลอยเหนือ content หรือไม่ (`Peek` ไม่ public):
  switch ที่ปักไว้เองจะถูก sidebar ที่ลอยบังและกดไม่ได้ หรือถ้า `raise` ไว้ตลอดก็จะลอยเหนือ dialog — รอ rune-kit มีที่ข้างปุ่ม
- [x] ปฏิทินเปิดที่ view ที่เลือกล่าสุดหลังเปิด Ore ใหม่ ("Calendar opens in the view last chosen … after a relaunch") — เก็บใน
  preferences (`calendar.view`); Ore นี้มีหน้าต่างเดียว
- [x] composer บอกเมื่อ From หายไป (0.0.9: "Account Removed", "From Address Unavailable") — ลบ account: composer ที่เขียน
  จากมันไป account แรกที่เหลือ (signature ของ account นั้นแทน) แล้วบอก, ไม่เหลือ: บอกว่าไม่มีที่ส่งหรือเก็บ และปิดแล้วถามก่อน
  (Close Message); alias ที่เอาออก (ใน Settings หรือรายชื่อ send-as ที่ Gmail ให้มาใหม่) → address ของ account เอง แล้วบอก —
  ข้อความเดียวกับเดิม (`composer::account_removed`, `follow_accounts`); ต่างจากเดิม:
  - ที่ย้ายถูกเก็บทันทีที่ account ใหม่ เป็น draft ฉบับเดิมที่ย้าย Drafts (ไม่รอพิมพ์ต่อหรือปิด) และไปเฉพาะ account ที่มี Drafts
    ให้เก็บ — account ที่เพิ่งเพิ่มยังไม่มีจนกว่า server จะ list mailbox
  - ข้อความที่ไม่มีที่เก็บไปอยู่กับ account แรกที่เพิ่มเข้ามาเองเมื่อ Drafts ของมันมาถึง (เดิมค้างไม่มี From จนเลือกเอง) และคำถาม
    ก่อนปิดหายไป
  - composer ที่ยังเตรียมตอบหรือแก้เมลของ account ที่ลบ (ยังไม่มีอะไรที่เขียน) ปิดไปกับเมลนั้น; ปิด composer ที่ย่ออยู่แล้วต้องถาม
    → ขยายให้เห็นคำถาม
- [x] header ของปฏิทิน (0.0.21 "The calendar header keeps the title and Today in place in a narrow window", 0.0.22 "The
  arrows and Today sit on the same quiet track as the view tabs") — ‹ Today › บนรางพื้นเงียบสูงเท่า tab ของ view, tab กว้างเท่า
  ชื่อของมัน, และหน้าต่างแคบพับ view เป็นเมนู View ก่อนชื่อหน้าจะถูกตัด เหมือน `ViewThatFits` ของเดิม (ชื่อหน้าได้ที่ก่อน);
  ต่างจากเดิม:
  - เลือกจากความกว้างที่ layout ครั้งก่อนวัดได้ (ชื่อ, ที่ว่างของ toolbar, view) ด้วยกฎ pure (`Views::fitting`) แทนให้ layout
    ลองทุกแบบ — Rune ไม่มี `ViewThatFits`; ผลจึงตามขนาดหน้าต่างใน frame ถัดไป
  - แก้ไประหว่างทาง: anchor ของ Go to Date… ที่ห่อชื่อหน้าไม่หด ชื่อจึงล้นทับปุ่มด้านขวาเมื่อหน้าต่างแคบ แทนที่จะถูกตัดในที่ของมัน
- [x] เมนูบอกคีย์แบบที่ระบบเขียน — แก้ไประหว่างทาง: เมนูของแถว (Mark as Unread, Reply, …) เคยแสดงคีย์เป็นข้อความของ
  accelerator ("shift+u") เพราะ `MenuItem::shortcut` ของ rune-kit แสดงข้อความตามที่ให้ ไม่จัดให้แบบปุ่ม; ตอนนี้ `Keys::hint` ให้
  แบบที่ระบบเขียน (⇧U บน Mac, Shift+U ที่อื่น) ทั้งเมนูและ tooltip, และปุ่ม Save ของ editor ปฏิทินที่เขียน "⌘S" ไว้เองอ่านจากตาราง
  คีย์แทน จึงเป็น Ctrl+S นอก Mac
- [x] ช่องค้นของปฏิทินอยู่หัว sidebar เหนือเดือนแบบเดิม (`CalendarSidebar`: "Search Events") — เคยอยู่ท้าย toolbar กว้าง 192 pt
  ซึ่งในหน้าต่างแคบ (720 pt พร้อม sidebar) ทำให้ ‹ Today › กับ view ล้นทับชื่อหน้า; ต่างจากเดิม: ⌘F ขณะ sidebar ซ่อนเปิด sidebar
  แล้วเข้าช่อง (เดิม Find ใช้ไม่ได้จนกว่าจะเปิด sidebar เอง)
- [x] การแจ้งเตือนหรือผลค้นแสดง event ทันที (0.0.32 "A notification or a search result for this week selects that event at
  once") — คลิกการแจ้งเตือนไปทางเดียวกับกดผลค้น (`reveal_event` → `header::reveal`) จึงจบการค้นที่ค้างอยู่และเก็บ view ที่เปลี่ยนไป
  (เดิมของ Rune ข้ามไปเปลี่ยนหน้าตรง ๆ ผลค้นจึงยังบังหน้า); grid ชั่วโมงที่เปิดมาพร้อมรายละเอียดจัด event ไว้กลาง และรายละเอียดที่
  เปิดกับ event ใหม่เลื่อนให้มันเข้ามาในจอ — แก้ไประหว่างทาง: รายละเอียดเคยมี key เดียวสำหรับทุก event ที่เปิดต่อกันจึงค้างที่ตำแหน่ง
  เลื่อนของ event ก่อน
- [x] ตัวเลือกสีเดียวสำหรับ event และปฏิทิน (0.0.29 "Event and calendar colors come from one swatch picker") —
  `ColorPicker` แบบ `ColorSwatchPicker` ของเดิม: จุดในเป้าเท่าปุ่มเล็ก, วงในที่ที่เว้นไว้จึงไม่มีอะไรขยับ, ชื่อบน hover และ screen reader,
  ขึ้นบรรทัดใหม่ตามความกว้าง; ต่างจากเดิม: Calendar Settings คงสีของปฏิทินเองที่ palette ไม่มีไว้หน้าแถว (เดิมไม่มีสีไหนถูกเลือก
  และกลับไปไม่ได้นอกจาก Cancel). แก้ไประหว่างทาง: แถวสีใน editor ใช้ `wrap()` (ตัดบรรทัดของข้อความ) แทน `flex_wrap()` จึงไม่ขึ้น
  บรรทัดใหม่เมื่อแคบ และไม่มี role `radiogroup`; จุดที่สิทธิ์ไม่ให้แก้ตอนนี้จางแบบปุ่มที่ใช้ไม่ได้
- [x] กลับมาที่ปฏิทินแล้วทันวันนี้และ zone (0.0.27 "Calendar catches up on today and your time zone when you come back") —
  หน้าต่างที่กลับมา focus หรือการสลับมาครึ่งปฏิทินให้ zone ถามระบบใหม่ (`format::reread_zone`: jiff จำคำตอบไว้หลายนาที) แล้ว
  ปฏิทินอ่านนาฬิกาทันที; ปฏิทินวาดใหม่เมื่อ zone เปลี่ยนแม้นาทีเดิม (เดิมเทียบแค่เวลา) และรายการเมลอ่าน zone ทางเดียวกัน
- [x] ปฏิทินไม่ถูกวาดใหม่ทุก pass ที่ sync (0.0.27 "Calendar views stay put while a calendar syncs") — pass ที่อ่าน palette,
  settings หรือ token ของ list เดิมซ้ำเคยขยับ revision และลง journal ทุกครั้ง (วาดใหม่และเขียน disk ทั้งที่ไม่มีอะไรเปลี่ยน);
  ตอนนี้ `change_account` จดเฉพาะเมื่อค่าต่างจากเดิม
- [x] draft ที่ server ไม่ยอมเก็บรอใน Outbox (0.0.13 "A draft the server refused to keep appears in the Outbox") — แถวไอคอน
  เตือนพร้อมเหตุผลของ server และปุ่ม Discard… / Open, ปุ่มของ Outbox นับ "1 Draft Not Saved" เหมือนเดิม; รอจนเปิดแล้ว save ใหม่
  (upload อีกครั้ง) หรือทิ้ง และยังรอหลังเปิด Ore ใหม่ (V14 `refused_draft`); ต่างจากเดิม:
  - เรียงตามความเร่ง: เมลที่ไม่ได้ส่ง → draft ที่ไม่ได้ save (ใหม่สุดก่อน) → เมลที่ Ore ยังลองอยู่ (เดิมเรียงเมลทั้งหมดก่อน draft);
    ไอคอนและ help ของปุ่มตามแถวแรก, ประโยคหัวรายการบอกสิ่งที่ draft มีร่วมกันครั้งเดียว
  - draft ที่รอเพราะต่อ server ไม่ได้ชั่วคราว (เดิมอยู่ในรายการด้วย) ไม่อยู่: สถานะของ account ใน sidebar บอกอยู่แล้ว และมันไป
    เองเมื่อ server กลับมา ไม่มีอะไรให้ผู้ใช้ทำ
  - ย้าย draft ออกจาก Drafts (เช่นลง Trash) คือปล่อยมันแล้ว จึงออกจาก Outbox; ย้ายกลับก็กลับมารอ
  - Discard… ถามก่อน (Cancel เป็น default) และบอกว่าลบจาก Drafts ของ server ด้วยหรือไม่; ทิ้งขณะ composer ของมันเปิดอยู่ →
    composer ปิดโดยไม่ save จึงไม่มีใคร save มันกลับมา
  - notice ของ account บอกว่า draft "waits in the Outbox" แทน "saved on this computer only"
  - แก้ไประหว่างทาง: draft ที่ server ปฏิเสธหลังเคยมีสำเนาบน server เคยถูกนับว่า server มี save ล่าสุดแล้ว — สำเนาเก่าที่ server
    เปลี่ยนหรือหายจึงลากสิ่งที่ save ไว้ในเครื่องไปด้วย ตอนนี้ save ที่ถูกปฏิเสธนับว่าอยู่ที่นี่เท่านั้นและ draft ที่นี่ชนะ; และการปฏิเสธ
    save ที่มี save ใหม่กว่าตามมาระหว่างทางเคยทิ้ง upload ทั้งหมด save ใหม่จึงไม่ไปจนกว่าจะพิมพ์อีก ตอนนี้ save ใหม่ไปต่อ (อาจถูก
    เก็บ) และไม่บอกผู้ใช้ว่าถูกปฏิเสธ
- [x] ส่งไป server ที่ไม่จับมือ TLS ให้จบ ยอมแพ้แล้วลองใหม่ทีหลัง ไม่ถ่วงเมลของ account (0.0.33 "A mail server that stops
  partway through setting up a secure connection no longer makes Ore quit, and a send to a server that never finishes it gives
  up and tries again later instead of holding back that account's mail") — การจับมือทุกขั้นรอเท่าการอ่าน (60 s): server ที่หยุด
  กลางทางหรือเงียบไปเป็น Unreachable → `Unavailable` → ลองใหม่ทีหลังเอง (`Failure::Later`) ไม่มีอะไรทำให้ Ore ปิด (rustls คืน
  error ไม่ panic); test ทั้งสองแบบที่ `ore_net::stream` และการแปลงเป็น `Later` ที่ smtp. ต่างจากเดิม/แก้ไประหว่างทาง:
  - `Mailer` เคยเป็น worker เดียวของทุก account: server ของ account หนึ่งที่เงียบถ่วงเมลของทุก account ได้ถึงนาทีละครั้งทุกครั้งที่
    ลองใหม่ ตอนนี้ worker ต่อ account (ใช้ `Workers` ตัวเดียวกับรูปและ logo) — ลำดับในแต่ละ account เหมือนเดิม แต่ account อื่น
    ไม่ต้องรอ
  - error ของการจับมือที่ไม่ใช่ TLS เคยเป็นข้อความของ OS ("Resource temporarily unavailable (os error 11)") ตอนนี้เป็นประโยค
    เดียวกับ connection ที่หลุดหรือเงียบ ("The server took too long to answer.")
  - start worker ส่งเมลไม่ได้เคยไม่ปลุกหน้าต่าง ผลจึงค้างจนมีอะไรอื่นปลุก; `Workers::ask` คืน job ที่ทำไม่ได้กลับมาให้คนเรียกทำต่อ
    เอง (ส่งเมล: ล้มเป็น `Later`, invitation: อ่านจาก job นั้นบน UI thread, logo: ตอบว่าไปไม่ถึงเว็บ)
- [x] ลบ account แล้วเก็บกวาดต่อจนเสร็จ และลองใหม่ถ้ารอบแรกไม่จบ (0.0.13 "Removing an account keeps cleaning up, and tries
  again if the first pass does not finish") — สองสิ่งที่อาจค้างหลังลบถูกจำไว้ในไฟล์เมลใน transaction เดียวกับการลบ แล้วลองจน
  สำเร็จ เหมือนเดิม: secret ใน keychain (V15 `secret_to_forget`, เดิม `droppedAccount`: ลืมไม่ได้ → บอกว่า Ore จะลองอีกเมื่อเปิด
  ครั้งหน้า และทุกครั้งที่เปิด Ore กวาดรายการเงียบ ๆ; sign in ของ account ใหม่ที่ไม่ถูกเพิ่มหลังเก็บ secret แล้วก็อยู่ในรายการ
  เหมือน `markDropped`) และเมลที่ยังอ่านกลับได้จากไฟล์ (V15 `scrub_due`, เดิม `pendingScrub`: scrub หลัง save ที่ลบ แล้วลองอีก
  ตอนปิดและหลังเปิดครั้งหน้า); ต่างจากเดิม:
  - ไม่ VACUUM ทั้งไฟล์: ทุก connection เปิด `secure_delete` (แถวที่ลบและ page ที่ว่างถูกเขียนทับด้วยศูนย์ทันที — SQLite ที่ Ore
    bundle มาทำได้ทุกระบบ ต่างจากของ macOS ที่เดิมใช้ ซึ่งได้แค่ `FAST`) scrub จึงเหลือแค่สร้าง index ค้นใหม่ (FTS5 `optimize`)
    และล้าง WAL (`wal_checkpoint(TRUNCATE)`): ไม่ต้องมีที่ว่างเท่าไฟล์และไม่ถือ write ไว้นาน จึงไม่ต้องนับครั้งที่ลองแล้วลดเหลือ
    วันละครั้งแบบเดิม; มีโปรแกรมอื่นอ่านไฟล์อยู่ → ยังค้าง ไม่นับว่าสำเร็จ (test ทุกทางอ่าน bytes ของไฟล์และ WAL ตรง ๆ)
  - id ของ sign in ใหม่เข้ารายการก่อน sign in เริ่ม ไม่ใช่หลังล้ม: ไม่มีช่วงที่ secret ถูกเก็บแล้วแต่ยังไม่มีใครรู้ว่าต้องลืม
  - ไฟล์จาก Ore ก่อน V15 (ยังไม่เคยออกให้ใช้) ไม่ถูก VACUUM ย้อนหลังครั้งเดียว: การลบก่อนหน้านั้นอาจเหลือร่องรอยใน page ที่ว่าง
  - body และไฟล์แนบอยู่ใน database ไม่มีโฟลเดอร์ให้ลบตามทีหลัง (`finishDropping` ของเดิม)
  - แก้ไประหว่างทาง: ปฏิทินของ account ที่ลบเคยรอ sync ของปฏิทินเอาออกใน poll ถัดไป (save คนละครั้งกับเมล) ตอนนี้ออกใน save
    เดียวกัน; รหัสที่ให้ใหม่ใน Password Required กับ account ที่ถูกลบระหว่างรอ server เคยค้างใน keychain ตลอดไป ตอนนี้เข้ารายการ
    แล้วถูกลืม
- [x] ผลค้นแสดงส่วนของ body ที่เจอ (0.0.17 "A match in the body opens on that part of the message instead of the first lines")
  — แถวของผลค้นแสดง excerpt รอบคำที่เจอแทนบรรทัดแรก และคำที่เจอเป็นตัวหนา เหมือน `MessageRow` ของเดิม: มีตั้งแต่ M4d/M5a
  (`message-list/excerpts`, ตัดบน disk thread)
- [x] จำนวนที่ยังไม่อ่านนับทั้ง mailbox (0.0.26 "Unread counts cover the whole mailbox") — นับเมลทุกฉบับใน mailbox ที่ Ore
  เก็บ ไม่ใช่แค่แถวที่ list แสดง เหมือนเดิมที่นับจากเมลในเครื่อง (`message_unread`) ไม่ใช่ตัวเลขของ server: มีอยู่แล้ว
  (`MailStore::unread_count`, index ต่อ mailbox)
- [x] เส้นเหนือแถบล่างของ sidebar (0.0.3 / 0.0.18 "one line above the footer") — ถูกแทนในเดิมเองด้วยขอบที่จาง (0.0.23 "Rows that
  scroll under the sidebar footer blur", `scrollEdgeEffectStyle(.soft)`, ไม่มี `Divider` ที่แถบล่างใน source ล่าสุด) ซึ่ง Ore นี้ทำ
  แล้วข้างบน
- [x] ลิงก์โทรศัพท์ (`tel:`) เปิดได้ (0.0.28 "Links in an event open only web, mail, and phone addresses") — เบอร์ dial-in ของ
  call, ที่ของ event ที่เขียนเป็น `tel:` และเบอร์ที่เขียนไว้ใน notes เป็นลิงก์ กดแล้วส่งให้แอปโทรของระบบ (FaceTime/iPhone บน Mac,
  แอปที่รับ `tel` บน Windows และ Linux); ลิงก์ `tel:` ที่ผู้ส่งเขียนในเมลก็เปิดได้เช่นกัน; ต่างจากเดิม:
  - `Tx::open_url` ของ Rune เปิดแค่ `http:`, `https:` และ `mailto:` (ชุดเดียวกับ web build ของมัน) Ore จึงส่งเบอร์ให้ระบบเองแบบ
    เดียวกับที่ทำกับ notifications และ keychain: `Dialer` (trait) บน worker "ore-phone" (`app/phone.rs`), `SystemDialer` = crate
    `open` (`open` ของ macOS, `xdg-open`/`gio` ของ Linux, `ShellExecuteW` ของ Windows ไม่ผ่าน PowerShell), `MemoryDialer` ใน demo,
    scene และ test (เบอร์ของ demo เป็นของสมมติ ไม่เคยถึงแอปโทรจริง); ไม่มีแอปไหนโทรได้ → notice "Couldn’t call …: no app on this
    computer makes calls." แทนการเงียบ; web และ mail ยังไปทาง Rune
  - เดิมหาเบอร์ใน notes ด้วย `NSDataDetector` (ของ Apple, ผลต่างกันตาม locale); Ore หาเองด้วย `document::phone_numbers` แบบระวัง
    ซึ่งได้ผลเดียวกันทุกระบบ: สากล `+` 7–15 หลัก, ในประเทศขึ้นต้น `0` 9–12 หลัก, อเมริกาเหนือ 3-3-4 — วันที่ เวลา meeting ID,
    PIN, เลขบัญชี เลขบัตร และ version ไม่ถูกเดาเป็นเบอร์; ลิงก์ที่เขียนไว้แล้วชนะเบอร์หรือ address ที่อยู่ในมัน
  - เบอร์ dial-in เดิมเป็นข้อความ ตอนนี้เป็นลิงก์ (PIN ต่อท้ายเป็นข้อความจาง ไม่ใช่ส่วนของลิงก์ เพราะลิงก์โทรแค่เบอร์); ที่ของ event
    ที่เป็น `tel:` หรือ `mailto:` เป็นลิงก์ที่แสดงเบอร์หรือที่อยู่ (เดิมรับแค่ URL ที่แสดง host)
  - ลิงก์ `tel:` ตัดช่องว่างที่แบ่งกลุ่มตัวเลข และต้องมี 3–15 หลัก (`tel:12`, `tel:*2767*3855#` ไม่ใช่ลิงก์) — ไม่มี host จึงไม่มี
    risk ให้ถาม; เบอร์สากลที่เขียน trunk `(0)` โทรโดยไม่มีมัน
  - demo: Meet ของ demo มีเบอร์ dial-in (ช่วง 555-01xx ที่สงวนไว้ให้เรื่องแต่ง) พร้อม PIN, design review มีเบอร์ห้องใน notes
  - แก้ไประหว่างทาง: ore-calendar เคยมีรายชื่อ scheme ของตัวเอง (`is_openable`, รวม `tel`) ให้ที่อยู่ของ video call ซึ่งทุกที่ต้อง
    `Href::parse` ซ้ำ ตอนนี้ `Conference::video_link` ให้ `Href` ที่เป็น web เลย
- [x] accent ที่เลือกใน System Settings แทน vermilion (0.0.15 "An accent you chose in System Settings still replaces vermilion")
  — unread dot, flag และ "ตอนนี้" ของปฏิทิน (วันนี้, เส้นเวลาปัจจุบัน, เดือนนี้ใน Year) เป็นสี accent ที่ผู้ใช้เลือกใน System
  Settings › Appearance ทั้งสอง appearance, Multicolor ให้ vermilion ของ Ore เหมือนเดิม และเปลี่ยนตามทันทีที่ผู้ใช้เลือกใหม่; ต่างจากเดิม:
  - เดิม AppKit ตัดสินให้ (`AccentColor` asset ของแอปถูกแทนเมื่อผู้ใช้เลือก accent); Rune ให้สีปัจจุบัน (`rune::system_accent()`,
    วาดหน้าต่างใหม่เองเมื่อเปลี่ยน) แต่รายงานน้ำเงินของ macOS ทั้งตอน Multicolor และตอนเลือกน้ำเงิน Ore จึงถาม defaults เองว่ามี
    `AppleAccentColor` ไหม (ค่าที่ AppKit ใช้ตัดสินเหมือนกัน; `app/accent/macos.rs`) บน worker "ore-accent" — ตอนเริ่ม ก่อนหน้าต่าง
    แสดง (คำตอบมาก่อน frame แรก ไม่เห็น vermilion วาบก่อน) และทุกครั้งที่ Ore กลับมาหน้าสุด เพราะการเลือกเกิดในแอปอื่น; สีที่ระบบ
    เปลี่ยนตามมาใน `poll` เอง (`App::take_accent` สร้าง `Theme` ใหม่เฉพาะเมื่อ `Accent` เปลี่ยน)
  - Windows และ Linux คง vermilion: Windows มี accent เสมอ ไม่เคยปล่อยให้แต่ละแอปใช้สีตัวเอง จึงไม่มีทางรู้ว่าผู้ใช้ "เลือก"
    และ Rune บน Linux ไม่รายงาน accent; demo, scene และ test (`Outside::memory`) ก็คง vermilion ไม่อ่านค่าของผู้ใช้
  - ตัวอักษรบน signal (เลขของวันนี้) เป็นสีขาวเหมือน `alternateSelectedControlTextColor` ของเดิม อ่านได้บน accent ทุกสี
  - scene `reading-accent` และ `calendar-week-accent` แสดง Ore ใน accent ที่เลือก (headless เป็นน้ำเงินของ macOS)
